# Список встроенных команд Raycast для плагина Raycast (константа RAYCAST в plugins/raycast/src/builtins.ts; до 0.17.0 -
# в окне программы, app/src/lib/raycast.ts).
# Своего списка команд Raycast наружу не отдаёт (базы зашифрованы), поэтому снимаем его с кода самого Raycast:
#   python3 -I claude-docs/raycast-builtins.py > /tmp/raycast.js
# и заменяем строки между `export const RAYCAST: RaycastGroup[] = [` и `];` на вывод. Снято на Raycast 2.18 (macOS); вышел новый - прогнать.
#
# Как Raycast строит ссылку встроенной команды (backend/index.mjs, функция с `://extensions/raycast/`):
#   raycast://extensions/raycast/<slug заголовка расширения>/<deeplinkName команды или slug её заголовка>
# slug - Kl(): NFD без диакритики, строчные, только a-z 0-9 пробел дефис, пробелы -> дефис.
# Расширение определено как jp({key:`…`,title:…, commands:{имя:z({title:…}) | rh({title:…})}}),
# доступность команды - availability: Hf = только macOS, Uf = только Windows, `internal` - для сотрудников.
import json
import re
import sys
import unicodedata

SRC = '/Applications/Raycast.app/Contents/Resources/macos-app_RaycastDesktopApp.bundle/Contents/Resources/backend/index.mjs'
s = open(sys.argv[1] if len(sys.argv) > 1 else SRC, encoding='utf-8', errors='replace').read()


def slug(t):
    t = unicodedata.normalize('NFD', t)
    t = ''.join(c for c in t if not unicodedata.combining(c)).lower().strip()
    t = re.sub(r'[^a-z0-9 -]', '', t)
    return re.sub(r'-+', '-', re.sub(r'\s+', '-', t))


def close(i):
    """i - на открывающей скобке; конец парной, строки и ${} внутри шаблонов пропускаются"""
    depth, j, n = 0, i, len(s)
    while j < n:
        c = s[j]
        if c in '`"\'':
            q = c
            j += 1
            while j < n and s[j] != q:
                if s[j] == '\\':
                    j += 1
                elif q == '`' and s[j] == '$' and s[j + 1] == '{':
                    j = close(j + 1)
                j += 1
        elif c in '{([':
            depth += 1
        elif c in '})]':
            depth -= 1
            if depth == 0:
                return j
        j += 1
    return n


def title_of(seg):
    m = re.match(r'\{title:(?:`([^`]*)`|\{macos:`([^`]*)`|[\w$]+\(\{macos:`([^`]*)`)', seg)
    return (m.group(1) or m.group(2) or m.group(3)) if m else None


def args_of(seg):
    m = re.search(r'\bargs:\[([^\]]*)\]', seg[:1500])
    out = []
    for tok in re.findall(r'\{[^}]*\}|[\w$]+', m.group(1)) if m else []:
        if not tok.startswith('{'):  # аргумент вынесен в переменную: sTt={required:!0,…}
            d = re.search(r'[,{ ]' + re.escape(tok) + r'=(\{[^}]*\})', s)
            tok = d.group(1) if d else '{}'
        name, ph = re.search(r'name:`([^`]*)`', tok), re.search(r'placeholder:`([^`]*)`', tok)
        if name:
            out.append([name.group(1), ph.group(1) if ph else name.group(1)] + ([1] if 'required:!0' in tok else []))
    return out


exts = {}
for m in re.finditer(r'\bjp\(\{key:`([^`]+)`,title:(?:`([^`]+)`|\{macos:`([^`]+)`)', s):
    start = m.start() + 3
    body = s[start:close(start)]
    cm = body.find('commands:{')
    cmds = []
    if cm >= 0:
        cb = start + cm + len('commands:')
        ce, j = close(cb), cb + 1
        while j < ce:
            mm = re.compile(r'(\w+):(\w+)\(').match(s, j)
            if not mm:
                j += 1
                continue
            p = s.find('(', mm.start())
            e = close(p)
            seg = s[p + 1:e]
            t = title_of(seg)
            dn = re.search(r'deeplinkName:`([^`]+)`', seg[:2000])
            typ = re.search(r'\btype:`([^`]+-command)`', seg[:400])
            av = re.search(r'availability:(?:`([^`]+)`|([A-Za-z_$][\w$]*)|\{([^}]*)\})', seg[:1500])
            if t:
                cmds.append({'link': dn.group(1) if dn else slug(t), 'title': t, 'type': typ.group(1) if typ else None,
                             'avail': (av.group(1) or av.group(2) or av.group(3)) if av else None, 'args': args_of(seg)})
            j = e + 1
            while j < ce and s[j] in ',.':
                j = close(s.find('(', j)) + 1 if s[j] == '.' else j + 1  # .actions([...]) после команды
    title = m.group(2) or m.group(3)
    exts[m.group(1)] = {'title': title, 'slug': slug(title), 'commands': cmds}

# Что показать в окне: ключ расширения -> значок окна (ICON) и слова для поиска по-русски
GROUPS = [
    ('window-management', 'window', 'окна окно размер половина экран'),
    ('system', 'power', 'система звук громкость сон блокировка выключить'),
    ('ai', 'sparkles', 'ии нейросеть чат'),
    ('screen-awareness', 'eye', 'ии экран скриншот'),
    ('dictation', 'mic', 'диктовка голос речь'),
    ('clipboard-history', 'paste', 'буфер обмена вставить'),
    ('emoji-picker', 'smile', 'эмодзи смайлы символы'),
    ('raycast-focus', 'target', 'фокус концентрация'),
    ('notes', 'note', 'заметки'),
    ('screenshots', 'screenshot', 'скриншоты снимки'),
    ('navigation', 'search', 'окна меню навигация'),
    ('file-search', 'folder', 'файлы поиск'),
    ('snippets', 'text', 'сниппеты шаблоны текст'),
    ('quicklinks', 'open', 'ссылки'),
    ('calendar', 'calendar', 'календарь встречи'),
    ('calculator', 'raycast', 'калькулятор погода'),
    ('translator', 'raycast', 'перевод переводчик'),
    ('dictionary', 'raycast', 'словарь'),
    ('raycast-core', 'raycast', 'raycast'),
]
MAC = {None, 'Hf', 'production', 'macos:`production`'}  # остальное - Windows, для сотрудников или неизвестно
# служебное, первый запуск, импорт/экспорт, создание и настройки - кнопке не нужны
SKIP = re.compile(r'^(install-update|upgrade-to-|release-notes|announcement|sign-in-again|get-started|widgets-introduction|get-raycast-agents|'
                  r'manage-widgets|manage-taskbar|show-onboarding|raycast-wrapped|open-pro-walkthrough|become-an-affiliate|open-affiliate|'
                  r'migrate-from|export-|import-|restore-automatic|toggle-diagnostic|copy-raycast|reveal-raycast|share-raycast|send-feedback|'
                  r'open-manual|changelog|create-ai-command|create-preset|create-automation|create-focus-category|create-command|create-layout|'
                  r'create-style|create-quicklink|create-snippet|create-script|file-search-is|show-.*-usage|manage-models|profile|show-memory|'
                  r'custom-instructions|vocabulary|toggle-bounce|reset-raycast-window|show-theme-studio|check-for|edit-focus|'
                  r'search-focus-categories|search-presets|manage-automations|uninstall|manage-auto-quits|calculator-history|color|'
                  r'flight-tracker|travel-time|save-current-layout|toggle-grid-overlay|search-styles|dictation-history|capture-window)')


def js(v):
    return json.dumps(v, ensure_ascii=False).replace('"', "'")


total = 0
for key, icon, words in GROUPS:
    e = exts.get(key)
    if not e:
        print(f'// нет расширения {key}', file=sys.stderr)
        continue
    items, seen = [], set()
    for c in e['commands']:
        if c['avail'] not in MAC or c['type'] == 'ai-extension-command' or c['link'] in seen:
            continue
        # «Send … to AI» у AI - старые адреса, Raycast сам ведёт их в Screen Awareness
        if (key == 'ai' and c['link'].startswith('send-')) or (key != 'screen-awareness' and SKIP.match(c['link'])):
            continue
        seen.add(c['link'])
        items.append('[' + ', '.join([js(c['link']), js(c['title'])] + ([js(c['args'])] if c['args'] else [])) + ']')
    total += len(items)
    rows, cur = [], '    '
    for it in items:
        if len(cur) + len(it) + 2 > 150 and cur.strip():
            rows.append(cur.rstrip())
            cur = '    '
        cur += it + ', '
    rows.append(cur.rstrip().rstrip(','))
    print(f"  [{js(e['slug'])}, {js(e['title'])}, {js(icon)}, {js(words)}, [\n" + '\n'.join(rows) + ',\n  ]],')
print(f'// {total} команд', file=sys.stderr)
