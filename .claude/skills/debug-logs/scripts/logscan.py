#!/usr/bin/env python3
"""Разбор журналов StreamDeck: технического журнала программы (streamdeck.log и .1..4) и сохранённых журналов платы.

  logscan.py sessions                 запуски программы: версия, прошивка платы, прошивки, предупреждения
  logscan.py problems [-s S]          WARN/ERROR по видам (числа заменены на N): сколько, когда первый и последний
  logscan.py around ВРЕМЯ [-w СЕК]    строки вокруг момента (ВРЕМЯ: 01:25:53, 01:25, или 2026-12-16 01:25:53)
  logscan.py links [-s S]             связь с платой по порядку: порт, потеря (сколько без связи), сон, прошивка, перезагрузки
  logscan.py usb [-s S]               почему пропадала плата: системный журнал macOS вокруг каждой потери (кабель или плата)
  logscan.py keys [-s S]              задержка нажатий по прошивке: (приход up - приход down) - ms платы, непарные
  logscan.py wire [-s S]              обмен с платой: сколько каких сообщений, самые плотные секунды
  logscan.py board [ФАЙЛ] [--all]     сохранённый журнал платы (по умолчанию самый свежий): шапка, сводка, WARN/ERROR

-s: last (последний запуск, по умолчанию; у keys и usb - all), all, номер запуска из sessions (-1 - последний),
    или версия программы (0.9.5 - все её запуски). --from/--to ВРЕМЯ - ещё и по времени.
--dir: папка журналов (по умолчанию ~/Library/Logs/local.streamdeck.host).
Только стандартная библиотека Python 3.
"""
import argparse, datetime as dt, glob, json, os, re, subprocess, sys
from collections import Counter, defaultdict

LOG_DIR = os.path.expanduser('~/Library/Logs/local.streamdeck.host')
REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..', '..'))  # .claude/skills/debug-logs/scripts
LINE = re.compile(r'^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}) (\w+)\s+\[(\w+)\s*\] (.*)$')
START = re.compile(r'StreamDeck (\S+) started \(pid (\d+)\)')
ONLINE = re.compile(r'board online: .*firmware (\S+), protocol (\d+)')


def ts(s):
    return dt.datetime.strptime(s, '%Y-%m-%d %H:%M:%S.%f')


class L:
    __slots__ = ('t', 'raw', 'lvl', 'src', 'text', 'sess', 'fw')

    def __init__(self, t, raw, lvl, src, text):
        self.t, self.raw, self.lvl, self.src, self.text = t, raw, lvl, src, text
        self.sess, self.fw = 0, '?'


def read_app(d):
    """Все строки по порядку: streamdeck.4.log (самый старый) .. streamdeck.log. Номер запуска и прошивка - к каждой"""
    files = sorted(glob.glob(os.path.join(d, 'streamdeck.[0-9].log')), reverse=True) + [os.path.join(d, 'streamdeck.log')]
    lines, sessions = [], []  # sessions: dict(n, ver, pid, start)
    fw = '?'
    for f in files:
        if not os.path.exists(f):
            continue
        for raw in open(f, encoding='utf-8', errors='replace'):
            m = LINE.match(raw.rstrip('\n'))
            if not m:
                continue  # строк без шапки диагностика не пишет; на всякий случай пропускаем
            l = L(ts(m.group(1)), raw.rstrip('\n'), m.group(2), m.group(3), m.group(4))
            if l.src == 'app':
                s = START.search(l.text)
                if s:
                    sessions.append(dict(n=len(sessions) + 1, ver=s.group(1), pid=s.group(2), start=l.t))
                    fw = '?'
            if l.src == 'deck':
                o = ONLINE.search(l.text)
                if o:
                    fw = o.group(1)
            l.sess, l.fw = len(sessions), fw
            lines.append(l)
    if not lines:
        sys.exit(f'нет журнала программы в {d}')
    return lines, sessions


def parse_time(s, lines):
    """Время из аргумента. Без даты - день последней строки журнала (а если так выходит позже неё - день раньше)"""
    s = s.strip()
    for fmt in ('%Y-%m-%d %H:%M:%S.%f', '%Y-%m-%d %H:%M:%S', '%Y-%m-%d %H:%M'):
        try:
            return dt.datetime.strptime(s, fmt)
        except ValueError:
            pass
    t = None
    for fmt in ('%H:%M:%S.%f', '%H:%M:%S', '%H:%M'):
        try:
            t = dt.datetime.strptime(s, fmt).time()
            break
        except ValueError:
            pass
    if t is None:
        sys.exit(f'не понял время: {s}')
    last = lines[-1].t
    r = dt.datetime.combine(last.date(), t)
    return r - dt.timedelta(days=1) if r > last + dt.timedelta(minutes=1) else r


def pick(lines, sessions, a, default='last'):
    sel = a.s or default
    if sel == 'all':
        keep = set(range(0, len(sessions) + 1))
    elif sel == 'last':
        keep = {len(sessions)}
    elif re.fullmatch(r'-?\d+', sel):
        n = int(sel)
        keep = {len(sessions) + 1 + n if n < 0 else n}
    else:
        keep = {s['n'] for s in sessions if s['ver'] == sel}
        if not keep:
            sys.exit(f'запусков версии {sel} в журнале нет (logscan.py sessions)')
    out = [l for l in lines if l.sess in keep]
    if a.since:
        t0 = parse_time(a.since, lines)
        out = [l for l in out if l.t >= t0]
    if a.until:
        t1 = parse_time(a.until, lines)
        out = [l for l in out if l.t <= t1]
    return out


def hm(t):
    return t.strftime('%m-%d %H:%M:%S')


# ================================================ // КОМАНДЫ
def cmd_sessions(lines, sessions, a):
    by = defaultdict(list)
    for l in lines:
        by[l.sess].append(l)
    print(f'{"№":>3} {"версия":8} {"начало":15} {"конец":15} {"строк":>6} {"WARN":>4} {"ERR":>3} {"нажатий":>7} прошивка платы (протокол), события')
    for n in range(0, len(sessions) + 1):
        ls = by.get(n)
        if not ls:
            continue
        s = sessions[n - 1] if n else dict(ver='?', start=ls[0].t)
        fws = []
        for l in ls:
            o = ONLINE.search(l.text) if l.src == 'deck' else None
            if o and (not fws or fws[-1] != f'{o.group(1)} (p{o.group(2)})'):
                fws.append(f'{o.group(1)} (p{o.group(2)})')
        notes = Counter()
        for l in ls:
            if l.src == 'deck':
                for key, word in (('flashed', 'прошита'), ('flashing failed', 'прошивка не удалась'), ('board lost', 'потеряна'),
                                  ('left USB to sleep', 'уснула'), ('going to sleep on its own', 'уснула сама'), ('woke up', 'проснулась')):
                    if key in l.text:
                        notes[word] += 1
            if l.src == 'wire' and l.text.startswith('< ') and not l.text[2:].startswith('{'):
                notes['текст загрузчика'] += 1
        keys = sum(1 for l in ls if l.src == 'key' and ' Down ' in l.text)
        warn = sum(1 for l in ls if l.lvl == 'WARN')
        err = sum(1 for l in ls if l.lvl == 'ERROR')
        ev = ', '.join(f'{k} ×{v}' for k, v in notes.items())
        print(f'{n:>3} {s["ver"]:8} {hm(ls[0].t):15} {hm(ls[-1].t):15} {len(ls):>6} {warn:>4} {err:>3} {keys:>7} {" → ".join(fws) or "плата не отвечала"}{"; " + ev if ev else ""}')
    last = next((l.fw for l in reversed(lines) if l.fw != '?'), '?')
    print(f'\nСборка прошивки (state.fw = первые 8 байт SHA-256 firmware.elf): на плате в последний раз — {last}')
    for name, f in (('вложена в последнюю сборку программы', 'app/src-tauri/firmware/firmware.bin'),
                    ('последняя сборка PlatformIO', 'firmware/.pio/build/esp32c3/firmware.bin')):
        print(f'  {name}: {fw_id(os.path.join(REPO, f))}  ({f})')
    print('  Установленная программа несёт ту прошивку, с которой её собрали: после сборки её ещё надо установить и прошить плату.')


def fw_id(path):
    """Сборка из образа: SHA-256 firmware.elf лежит в описании программы на 0xB0 (как app_hash в flash.rs)"""
    try:
        d = open(path, 'rb').read(0xB8)
    except OSError:
        return 'нет файла'
    return d[0xB0:0xB8].hex() if len(d) >= 0xB8 and d[0] == 0xE9 else 'не образ ESP'


def norm(text):
    text = re.sub(r'/dev/cu\.\S+?(?=[):,\s]|$)', '/dev/cu.*', text)
    return re.sub(r'\d+', 'N', text)


def cmd_problems(lines, sessions, a):
    ls = [l for l in pick(lines, sessions, a) if l.lvl in ('WARN', 'ERROR')]
    if not ls:
        print('WARN/ERROR нет')
        return
    # то же предупреждение по-русски для окна ([ui]) пишется в ту же миллисекунду - копии не показываем
    other = {l.t for l in ls if l.src != 'ui'}
    copies = sum(1 for l in ls if l.src == 'ui' and l.t in other)
    ls = [l for l in ls if not (l.src == 'ui' and l.t in other)]
    if copies:
        print(f'(скрыто копий для окна [ui]: {copies})')
    g = {}
    for l in ls:
        k = (l.lvl, l.src, norm(l.text))
        if k not in g:
            g[k] = [0, l.t, l.t, l.text]
        g[k][0] += 1
        g[k][2] = l.t
    for (lvl, src, _), (n, t0, t1, ex) in sorted(g.items(), key=lambda kv: (kv[0][0] != 'ERROR', -kv[1][0])):
        when = hm(t0) if n == 1 else f'{hm(t0)} .. {hm(t1)}'
        print(f'{lvl:5} [{src:6}] ×{n:<3} {when}  {ex[:220]}')


KEY_SRC = ('key', 'job', 'action', 'hold')


def is_key_line(l):
    return l.src in KEY_SRC or (l.src == 'ui' and l.text.startswith('Кнопка ')) or \
        (l.src == 'wire' and l.text.startswith('< {"t":"key"'))


def cmd_around(lines, sessions, a):
    t = parse_time(a.time, lines)
    w = dt.timedelta(seconds=a.w)
    win = [l for l in lines if t - w <= l.t <= t + w]
    before = [l for l in lines if l.t < t - w]
    after = [l for l in lines if l.t > t + w]
    if before and not any(l.t <= t for l in win):
        p = before[-1]
        print(f'   … предыдущая строка за {(t - p.t).total_seconds():.1f} с до момента:\n  ', p.raw[:300])
    hidden = Counter()
    for l in win:
        if a.no_wire and l.src == 'wire':
            continue
        if a.no_keys and is_key_line(l):
            hidden['нажатия' if l.src == 'key' and ' Down ' in l.text else '_'] += 1
            continue
        mark = '>>' if abs((l.t - t).total_seconds()) < 0.5 else '  '
        print(mark, l.raw[:400])
    if hidden['нажатия']:
        print(f'   … скрыто нажатий: {hidden["нажатия"]} (--no-keys)')
    if after and not any(l.t >= t for l in win):
        n = after[0]
        print(f'   … следующая строка через {(n.t - t).total_seconds():.1f} с после момента:\n  ', n.raw[:300])


def cmd_links(lines, sessions, a):
    keys = ('opened', 'board online', 'board lost', 'left USB', 'sleep', 'woke', 'flash', 'cannot connect', 'board log not read', 'did not go')
    prev, bt, lost, n_lost = None, None, None, 0
    for l in pick(lines, sessions, a):
        if l.src == 'app' and 'started' in l.text:
            bt, lost = None, None
        if l.src == 'deck' and 'bluetooth keyboard:' in l.text:
            if l.text == bt:
                continue  # то же состояние после переподключения - не новость
            bt = l.text
        elif not ((l.src == 'deck' and any(k in l.text for k in keys)) or (l.src == 'app' and 'started' in l.text)
                  or (l.src == 'wire' and l.text.startswith('< ') and not l.text[2:].startswith('{'))
                  or (l.src == 'ui' and l.lvl == 'WARN' and 'Bluetooth' in l.text)):
            continue
        boot = l.src == 'wire'
        text = 'ТЕКСТ ЗАГРУЗЧИКА ЧИПА (плата перезагрузилась): ' + l.text[2:120] if boot else l.text[:200]
        if text == prev:
            continue
        prev = text
        if l.src == 'deck' and ('board lost' in l.text or 'left USB' in l.text):
            lost = l.t
            n_lost += 'board lost' in l.text
        elif l.src == 'deck' and 'board online' in l.text and lost:
            text += f'   ← без связи {(l.t - lost).total_seconds():.1f} с'
            lost = None
        print(f'{l.t.strftime("%m-%d %H:%M:%S.%f")[:-3]} {l.lvl:5} [{l.src:4}] {text}')
    if n_lost:
        print(f'\nпотерь связи (board lost): {n_lost}. Кабель это или плата — logscan.py usb')


# ================================================ // СИСТЕМНЫЙ ЖУРНАЛ macOS
MAC_PRED = ('(eventMessage CONTAINS "CC] active:") OR (eventMessage CONTAINS "0x303a/1001" AND '
            '(eventMessage CONTAINS "terminateDevice" OR eventMessage CONTAINS "enumerated"))')


def mac_usb(t0, t1):
    """События USB из журнала macOS за [t0, t1]: (время, что, порт). Медленно: сутки - минуты, несколько секунд - ~1.5 с.
    None - журнал не прочитать. Полный путь: в zsh `log` - встроенная команда; --start без долей секунды"""
    fmt = '%Y-%m-%d %H:%M:%S'
    try:
        r = subprocess.run(['/usr/bin/log', 'show', '--style', 'compact', '--start', t0.strftime(fmt), '--end', t1.strftime(fmt),
                            '--predicate', MAC_PRED], capture_output=True, text=True, timeout=120)
    except (OSError, subprocess.TimeoutExpired):
        return None
    out = []
    for line in r.stdout.splitlines():
        m = re.match(r'^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}) ', line)
        if not m:
            continue
        what = ('cc-off' if 'active: NO' in line else 'cc-on' if 'active: YES' in line else
                'gone' if 'terminateDevice' in line else 'back' if 'enumerated' in line else '?')
        port = re.search(r'\[(Port-[^:\]]+)', line)
        out.append((ts(m.group(1)), what, port.group(1) if port else ''))
    return out


def cmd_usb(lines, sessions, a):
    ls = pick(lines, sessions, a, default='all')
    losses = []  # (время потери, сон ли, когда снова на связи)
    for i, l in enumerate(ls):
        if l.src == 'deck' and ('board lost' in l.text or 'left USB to sleep' in l.text):
            back = next((x.t for x in ls[i:] if x.src == 'deck' and 'board online' in x.text), None)
            losses.append((l.t, 'left USB' in l.text, back))
    if not losses:
        print('потерь связи с платой нет')
        return
    if len(losses) > a.top:
        print(f'потерь {len(losses)}, смотрю последние {a.top} (--top N)')
        losses = losses[-a.top:]
    print('Системный журнал macOS (ядро, USB) вокруг каждой потери. Отсоединение на линии CC разъёма USB-C Mac — штекер\n'
          'потерял контакт (кабель, гнездо платы, порт); Mac при этом снимает питание с порта, и журнал платы начинается заново.\n')
    kinds = Counter()
    for t, sleep, back in losses:
        ev = mac_usb(t - dt.timedelta(seconds=3), t + dt.timedelta(seconds=2))
        down = f'без связи {(back - t).total_seconds():.1f} с' if back else 'на связь не вернулась'
        head = f'{t.strftime("%m-%d %H:%M:%S.%f")[:-3]} {"сон по просьбе" if sleep else "board lost":14} {down:24}'
        if ev is None:
            print(head, 'системный журнал не прочитать')
            continue
        cc = [e for e in ev if e[1] == 'cc-off' and e[0] <= t]
        gone = [e for e in ev if e[1] == 'gone']
        if cc:
            later = mac_usb(t, t + dt.timedelta(seconds=30)) or []
            on = next((e for e in later if e[1] == 'cc-on'), None)
            ret = f', штекер вернулся через {(on[0] - cc[-1][0]).total_seconds():.1f} с' if on else ''
            why = f'КАБЕЛЬ/РАЗЪЁМ: {cc[-1][2]} — отсоединение CC за {(t - cc[-1][0]).total_seconds() * 1000:.0f} мс до потери{ret}'
            kinds['кабель/разъём'] += 1
        elif gone:
            why = 'плата ушла с USB сама (сон, перезагрузка, сбой) — или контакт пропал за хабом'
            kinds['плата ушла сама'] += 1
        elif ev:
            why = 'странно: есть события USB, но плата не пропадала'
            kinds['другое'] += 1
        else:
            why = 'в журнале macOS ничего: плата не пропадала из USB — или записи за это время уже не хранятся'
            kinds['нет записей'] += 1
        print(head, why)
    print('\nитого: ' + ', '.join(f'{k} {v}' for k, v in kinds.items()))


def cmd_keys(lines, sessions, a):
    down, rows, odd, held = {}, defaultdict(list), defaultdict(list), Counter()
    for l in pick(lines, sessions, a, default='all'):
        if l.src == 'app' and 'started' in l.text:
            down = {}
        if l.src != 'wire' or not l.text.startswith('< {"t":"key"'):
            continue
        try:
            o = json.loads(l.text[2:])
        except ValueError:
            continue
        k, e, grp = o.get('k'), o.get('e'), (l.fw, sessions[l.sess - 1]['ver'] if l.sess else '?')
        if e == 'down':
            if k in down:
                odd[grp].append(f'{hm(l.t)} кнопка {k}: второй down без up')
            down[k] = l.t
        elif e == 'hold':
            held[grp] += 1
        elif e == 'up':
            if k not in down:
                odd[grp].append(f'{hm(l.t)} кнопка {k}: up без down')
                continue
            d = (l.t - down.pop(k)).total_seconds() * 1000 - o.get('ms', 0)
            rows[grp].append((d, l.t, k, o.get('ms', 0)))
    if not rows:
        print('нажатий в журнале нет')
        return
    print('задержка = (приход up − приход down) − ms платы. Около 0 — плата шлёт сразу. >0 — застрял up, <0 — застрял down.')
    print('Время прихода ставит поток чтения порта (deck-read), поэтому задержка — это плата и USB, а не программа.\n')
    print(f'{"прошивка":18} {"программа":9} {"нажатий":>7} {"медиана":>7} {"p90":>5} {"макс":>5} {">40мс":>9} {"удерж":>5} непарных')
    order = []
    for grp in rows:
        if grp not in order:
            order.append(grp)
    for grp in order:
        ds = rows[grp]
        ab = sorted(abs(x[0]) for x in ds)
        n = len(ab)
        big = sum(1 for x in ab if x > 40)
        print(f'{grp[0]:18} {grp[1]:9} {n:>7} {ab[n // 2]:>7.0f} {ab[int(n * .9)]:>5.0f} {ab[-1]:>5.0f} {big:>4} ({100 * big / n:>2.0f}%) {held[grp]:>5} {len(odd[grp])}')
    worst = sorted((x for g in order for x in rows[g]), key=lambda x: -abs(x[0]))[:a.top]
    if worst and abs(worst[0][0]) > 40:
        print('\nхудшие (время прихода up — по нему смотреть logscan.py around):')
        for d, t, k, ms in worst:
            if abs(d) > 40:
                print(f'  {t.strftime("%m-%d %H:%M:%S.%f")[:-3]} кнопка {k}: задержка {d:+.0f} мс (плата намерила {ms} мс)')
    for grp in order:
        for s in odd[grp][:5]:
            print('  непарное:', s)


def cmd_wire(lines, sessions, a):
    cnt, per_sec = Counter(), defaultdict(Counter)
    for l in pick(lines, sessions, a):
        if l.src != 'wire':
            continue
        d, body = l.text[:1], l.text[2:]
        m = re.match(r'\{"t":"(\w+)"', body)
        typ = m.group(1) if m else 'не JSON'
        if m and typ == 'key':
            e = re.search(r'"e":"(\w+)"', body)
            typ += ':' + (e.group(1) if e else '?')
        cnt[(d, typ)] += 1
        if d == '>':
            per_sec[l.t.replace(microsecond=0)][typ] += 1
    print('пинги, понги и куски журнала в журнал не пишутся — их здесь нет.\n')
    for d, name in (('>', 'программа → плате'), ('<', 'плата → программе')):
        items = [(t, n) for (dd, t), n in cnt.items() if dd == d]
        print(name + ': ' + (', '.join(f'{t} ×{n}' for t, n in sorted(items, key=lambda x: -x[1])) or '—'))
    peaks = sorted(per_sec.items(), key=lambda kv: -sum(kv[1].values()))[:a.top]
    if peaks:
        print('\nсамые плотные секунды отправки плате (лавина команд led — признак того, что плата сама прислала state):')
        for t, c in peaks:
            print(f'  {t.strftime("%m-%d %H:%M:%S")} ×{sum(c.values()):<3} ' + ', '.join(f'{k} {v}' for k, v in c.most_common()))


def cmd_board(a):
    f = a.file
    if not f:
        files = glob.glob(os.path.join(a.dir, 'board-log *.txt'))
        if not files:
            sys.exit('сохранённых журналов платы нет: попроси человека нажать «Журнал» → «Журнал платы» → «Сохранить»')
        f = max(files, key=os.path.getmtime)
    saved = dt.datetime.fromtimestamp(os.path.getmtime(f))
    age = int((dt.datetime.now() - saved).total_seconds() // 60)
    print(f'файл: {f}\nсохранён {saved:%m-%d %H:%M}, {f"{age // 60} ч {age % 60} мин" if age >= 60 else f"{age} мин"} назад')
    try:
        starts = [l.t for l in read_app(a.dir)[0] if l.src == 'app' and START.search(l.text)]
    except SystemExit:
        starts = []
    if starts and saved < starts[-1]:
        print(f'СТАРЕЕ последнего запуска программы ({starts[-1]:%m-%d %H:%M}): про то, что было после, в нём ничего нет —'
              ' нужен свежий («Журнал» → «Журнал платы» → «Сохранить»)')
    print()
    text = open(f, encoding='utf-8', errors='replace').read().split('\n')
    sec = 'head'
    n_tl = Counter()
    for line in text:
        if line.startswith('== '):
            sec = line.strip('= ').lower()
            print('\n' + line)
            continue
        if sec in ('head', 'summary'):
            if not line.strip() or line.startswith(('Levels:', 'Sources:', 'Times of')):
                continue
            print(line)
            continue
        m = re.match(r'^(\S+) (\w+)\s+\[(\w+)\s*\] (.*)$', line)
        if not m:
            continue
        n_tl[(m.group(3), m.group(2))] += 1
        in_range = True
        if a.since or a.until:
            clock = m.group(1).lstrip('+')
            in_range = (not a.since or clock >= a.since) and (not a.until or clock <= a.until)
        important = m.group(2) in ('WARN', 'ERROR') or (m.group(3) == 'board' and re.search(r'boot #|woke up|going to sleep', m.group(4)))
        if in_range and (a.all or important):
            print(line[:300])
    print('\nстрок по источникам и уровням: ' + ', '.join(f'{s}/{lv} {n}' for (s, lv), n in sorted(n_tl.items())))
    if not a.all:
        print('все строки: --all (можно с --from/--to ЧЧ:ММ:СС)')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--dir', default=LOG_DIR)
    sub = p.add_subparsers(dest='cmd', required=True)

    def add(name):
        sp = sub.add_parser(name)
        sp.add_argument('-s', help='запуск: last, all, номер, -1, версия')
        sp.add_argument('--from', dest='since')
        sp.add_argument('--to', dest='until')
        sp.add_argument('--top', type=int, default=8)
        return sp

    for n in ('sessions', 'problems', 'links', 'keys', 'wire', 'usb'):
        add(n)
    sp = add('around')
    sp.add_argument('time')
    sp.add_argument('-w', type=float, default=5, help='секунд в каждую сторону')
    sp.add_argument('--no-wire', action='store_true', help='без строк обмена с платой')
    sp.add_argument('--no-keys', action='store_true', help='без нажатий и их действий (только счёт)')
    sp = add('board')
    sp.add_argument('file', nargs='?')
    sp.add_argument('--all', action='store_true')
    a = p.parse_args()
    if a.cmd == 'board':
        return cmd_board(a)
    lines, sessions = read_app(a.dir)
    globals()['cmd_' + a.cmd](lines, sessions, a)


if __name__ == '__main__':
    try:
        main()
    except BrokenPipeError:
        pass
