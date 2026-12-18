"""Сколько тратит уже запущенный StreamDeck на Windows: всё дерево процессов вместе с WebView2.

  uv run --no-project --python 3.11 winbench.py tree              процессы и окна, без замера
  uv run --no-project --python 3.11 winbench.py now [сек]         замер как есть, окно не трогать
  uv run --no-project --python 3.11 winbench.py states [сек]      открыто -> свёрнуто -> крестик (трей) -> вернуть как было

Процессор - в тактах (QueryProcessCycleTime): время Windows начисляет тиками по 15,6 мс. Процессы не завершает.
"""
import ctypes as C
import ctypes.wintypes as W
import json
import statistics as st
import subprocess
import sys
import time

sys.stdout.reconfigure(encoding='utf-8')
EXE = 'streamdeck.exe'
ARGS = [a for a in sys.argv[1:] if not a.startswith('--')]
OPT = dict(a[2:].split('=', 1) for a in sys.argv[1:] if a.startswith('--'))     # --pid=123 --label=имя --runs=3
PID = int(OPT.get('pid', 0))
k32, u32, pdh, ntdll = C.WinDLL('kernel32', use_last_error=True), C.WinDLL('user32'), C.WinDLL('pdh'), C.WinDLL('ntdll')
k32.OpenProcess.restype = W.HANDLE
k32.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
k32.CloseHandle.argtypes = [W.HANDLE]
k32.GetProcessTimes.argtypes = [W.HANDLE] + [C.c_void_p] * 4
k32.GetCurrentProcess.restype = W.HANDLE
k32.SetProcessAffinityMask.argtypes = [W.HANDLE, C.c_size_t]
k32.CreateToolhelp32Snapshot.restype = W.HANDLE
k32.QueryProcessCycleTime.argtypes = [W.HANDLE, C.POINTER(C.c_ulonglong)]
k32.K32GetProcessMemoryInfo.argtypes = [W.HANDLE, C.c_void_p, W.DWORD]
k32.QueryFullProcessImageNameW.argtypes = [W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD)]
ntdll.NtQueryInformationProcess.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.ULONG, C.POINTER(W.ULONG)]


class PE32(C.Structure):
    _fields_ = [('dwSize', W.DWORD), ('cntUsage', W.DWORD), ('pid', W.DWORD), ('heap', C.c_size_t), ('mod', W.DWORD),
                ('threads', W.DWORD), ('ppid', W.DWORD), ('pri', W.LONG), ('flags', W.DWORD), ('name', W.WCHAR * 260)]


class MEM(C.Structure):
    _fields_ = [('cb', W.DWORD), ('faults', W.DWORD)] + [(n, C.c_size_t) for n in (
        'peak_ws', 'ws', 'a', 'b', 'c', 'd', 'pagefile', 'peak_pagefile', 'private', 'private_ws')] + [('shared', C.c_ulonglong)]


class VALUE(C.Structure):
    _fields_ = [('status', W.DWORD), ('double', C.c_double)]


class ITEM(C.Structure):
    _fields_ = [('name', W.LPWSTR), ('v', VALUE)]


k32.Process32FirstW.argtypes = k32.Process32NextW.argtypes = [W.HANDLE, C.POINTER(PE32)]
pdh.PdhAddEnglishCounterW.argtypes = [C.c_void_p, W.LPCWSTR, C.c_size_t, C.POINTER(C.c_void_p)]
pdh.PdhCollectQueryData.argtypes = [C.c_void_p]
pdh.PdhGetFormattedCounterArrayW.argtypes = [C.c_void_p, W.DWORD, C.POINTER(W.DWORD), C.POINTER(W.DWORD), C.c_void_p]


def processes():
    snap, e, out = k32.CreateToolhelp32Snapshot(2, 0), PE32(), {}
    e.dwSize = C.sizeof(e)
    ok = k32.Process32FirstW(snap, C.byref(e))
    while ok:
        out[e.pid] = (e.ppid, e.name)
        ok = k32.Process32NextW(snap, C.byref(e))
    k32.CloseHandle(snap)
    return out


def tree(procs=None):
    procs = procs or processes()
    roots = [PID] if PID else [p for p, (_, n) in procs.items() if n.lower() == EXE]
    if len(roots) != 1:
        sys.exit(f'нужен ровно один {EXE}, найдено: {roots}')
    ids = [roots[0]]
    # номер завершённого процесса Windows выдаёт заново: «потомок», который старше родителя, - чужой
    for pid in ids:
        ids += [p for p, (pp, _) in procs.items() if pp == pid and p not in ids and born(p) >= born(pid)]
    return ids


def born(pid):
    h, t = k32.OpenProcess(0x1000, False, pid), [W.FILETIME() for _ in range(4)]
    if not h:
        return 0
    k32.GetProcessTimes(h, *map(C.byref, t))
    k32.CloseHandle(h)
    return t[0].dwHighDateTime << 32 | t[0].dwLowDateTime


def kind(pid):
    h = k32.OpenProcess(0x1000, False, pid)
    buf, n = C.create_string_buffer(65536), W.ULONG()
    bad = ntdll.NtQueryInformationProcess(h, 60, buf, len(buf), C.byref(n))   # ProcessCommandLineInformation
    k32.CloseHandle(h)
    if bad:
        return '?'
    size = int.from_bytes(buf.raw[:2], 'little')
    line = buf.raw[16:16 + size].decode('utf-16-le', 'replace')
    for key in ('--utility-sub-type=', '--type='):
        if key in line:
            return line.split(key, 1)[1].split(' ', 1)[0].strip('"').split('.')[-1]
    return 'browser' if 'msedgewebview2' in line else 'app'


def image(pid):
    h, buf, n = k32.OpenProcess(0x1000, False, pid), C.create_unicode_buffer(1024), W.DWORD(1024)
    k32.QueryFullProcessImageNameW(h, 0, buf, C.byref(n))
    k32.CloseHandle(h)
    return buf.value


def stat(pid):
    h = k32.OpenProcess(0x1000, False, pid)
    if not h:
        return None
    cyc, mem = C.c_ulonglong(), MEM()
    mem.cb = C.sizeof(mem)
    k32.QueryProcessCycleTime(h, C.byref(cyc))
    k32.K32GetProcessMemoryInfo(h, C.byref(mem), mem.cb)
    k32.CloseHandle(h)
    return cyc.value, mem.private_ws / 2**20


class Gpu:
    def __init__(self):
        self.q = C.c_void_p()
        pdh.PdhOpenQueryW(None, 0, C.byref(self.q))
        self.c = {}
        for key, path in (('engine', r'\GPU Engine(*)\Utilization Percentage'), ('mem', r'\GPU Process Memory(*)\Dedicated Usage')):
            c = C.c_void_p()
            if pdh.PdhAddEnglishCounterW(self.q, path, 0, C.byref(c)):
                sys.exit('нет счётчика ' + path)
            self.c[key] = c
        self.collect()

    def collect(self):
        pdh.PdhCollectQueryData(self.q)

    def values(self, key):
        size, count, fmt = W.DWORD(), W.DWORD(), 0x200 | 0x8000
        pdh.PdhGetFormattedCounterArrayW(self.c[key], fmt, C.byref(size), C.byref(count), None)
        if not size.value:
            return []
        buf = C.create_string_buffer(size.value + 64)
        if pdh.PdhGetFormattedCounterArrayW(self.c[key], fmt, C.byref(size), C.byref(count), buf):
            return []
        items = C.cast(buf, C.POINTER(ITEM))
        return [(int(items[i].name.split('_')[1]), items[i].name, items[i].v.double) for i in range(count.value) if items[i].v.status in (0, 1)]


def windows(pids):
    found = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def each(hwnd, _):
        pid, title, r = W.DWORD(), C.create_unicode_buffer(200), W.RECT()
        u32.GetWindowThreadProcessId(hwnd, C.byref(pid))
        if pid.value in pids:
            u32.GetWindowTextW(hwnd, title, 200)
            u32.GetWindowRect(hwnd, C.byref(r))
            if title.value == 'StreamDeck':
                found.append({'hwnd': hwnd, 'visible': bool(u32.IsWindowVisible(hwnd)), 'minimized': bool(u32.IsIconic(hwnd)),
                              'rect': [r.left, r.top, r.right, r.bottom], 'dpi': u32.GetDpiForWindow(hwnd),
                              'foreground': u32.GetForegroundWindow() == hwnd})
        return True
    u32.EnumWindows(each, 0)
    return found


def measure(label, secs, runs=3):
    gpu, rows, parts = Gpu(), [], {}
    dwm = [p for p, (_, n) in processes().items() if n.lower() == 'dwm.exe']
    for _ in range(runs):
        ids = tree()
        a, t = {p: stat(p) for p in ids}, time.perf_counter()
        gpu.collect()
        time.sleep(secs)
        gpu.collect()
        b, dt = {p: stat(p) for p in ids}, time.perf_counter() - t
        mc = {p: (b[p][0] - a[p][0]) / dt / 1e6 for p in ids if a[p] and b[p]}
        eng = gpu.values('engine')
        rows.append({'mcycles_s': sum(mc.values()), 'private_mb': sum(b[p][1] for p in mc), 'procs': len(mc),
                     'gpu3d_pct': sum(v for p, n, v in eng if p in mc and n.endswith('engtype_3D')),
                     'dwm3d_pct': sum(v for p, n, v in eng if p in dwm and n.endswith('engtype_3D')),
                     'other3d_pct': sum(v for p, n, v in eng if p not in mc and p not in dwm and n.endswith('engtype_3D')),
                     'vram_mb': sum(v for p, _, v in gpu.values('mem') if p in mc) / 2**20})
        for p, v in mc.items():
            parts.setdefault(p, []).append((v, b[p][1]))
    out = {'state': label, **{k: round(st.median(r[k] for r in rows), 1) for k in rows[0]},
           'spread_mcycles': [round(r['mcycles_s'], 1) for r in rows],
           'by_process': {f'{kind(p)}:{p}': [round(st.median(x[i] for x in v), 1) for i in (0, 1)] for p, v in parts.items()}}
    print(json.dumps(out, ensure_ascii=False), flush=True)


def wait(test, what, limit=15):
    end = time.time() + limit
    while time.time() < end:
        if test():
            return
        time.sleep(0.05)
    sys.exit('не дождался: ' + what)


def settle(limit=12):
    # ждать, пока расход не станет ровным: три секунды подряд в пределах 15 % (или 3 Мтакт) друг от друга
    last, end = [], time.time() + limit
    while time.time() < end:
        ids = tree()
        a, t = {p: stat(p) for p in ids}, time.perf_counter()
        time.sleep(1)
        b = {p: stat(p) for p in ids}
        last = (last + [sum(b[p][0] - a[p][0] for p in ids if a[p] and b[p]) / (time.perf_counter() - t) / 1e6])[-3:]
        if len(last) == 3 and max(last) - min(last) <= max(3, 0.15 * max(last)):
            return


def main():
    u32.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    k32.SetProcessAffinityMask(k32.GetCurrentProcess(), 0xFFFF0000)
    mode = (ARGS + ['tree'])[0]
    if mode == 'win':                                                # win minimize|close|rect: одно действие с окном
        w = (windows(tree()) or sys.exit('окна нет'))[0]
        if ARGS[1] == 'minimize':
            u32.PostMessageW(w['hwnd'], 0x0112, 0xF020, 0)
            wait(lambda: windows(tree())[0]['minimized'], 'окно свернулось')
        elif ARGS[1] == 'size':                                      # размер снаружи, px экрана
            u32.SetWindowPos(w['hwnd'], None, 0, 0, int(ARGS[2]), int(ARGS[3]), 0x2 | 0x4 | 0x10)
        elif ARGS[1] == 'unfocus':                                   # фокус - панели задач, окно остаётся на виду
            u32.SetForegroundWindow(u32.FindWindowW('Shell_TrayWnd', None))
        elif ARGS[1] == 'close':
            u32.PostMessageW(w['hwnd'], 0x0010, 0, 0)
            wait(lambda: not any(x['visible'] for x in windows(tree())), 'окно закрылось')
        return print(json.dumps(windows(tree()), ensure_ascii=False))
    secs = float((ARGS + ['', ''])[1] or 8)
    ids = tree()
    win = windows(ids)
    print(json.dumps({'exe': image(ids[0]), 'windows': win}, ensure_ascii=False), flush=True)
    if mode == 'tree':
        for p in ids:
            print(p, kind(p), [round(x, 1) for x in stat(p) or ()])      # пусто - успел завершиться
        return
    if mode == 'now':
        settle()
        return measure(OPT.get('label', 'как есть'), secs, int(OPT.get('runs', 3)))
    if len(win) != 1:
        sys.exit('главное окно не найдено')
    hwnd, was = win[0]['hwnd'], win[0]
    one = lambda: windows(tree())[0]
    show = lambda: subprocess.run([image(ids[0])], timeout=20)      # второй запуск показывает окно первого (single-instance)
    try:
        show()
        wait(lambda: one()['visible'] and not one()['minimized'], 'окно открылось')
        settle()
        measure('открыто', secs)
        u32.PostMessageW(hwnd, 0x0112, 0xF020, 0)                    # WM_SYSCOMMAND, SC_MINIMIZE
        wait(lambda: one()['minimized'], 'окно свернулось')
        settle()
        measure('свёрнуто', secs)
        show()
        wait(lambda: not one()['minimized'], 'окно развернулось')
        settle()
        u32.PostMessageW(hwnd, 0x0010, 0, 0)                         # WM_CLOSE - как крестик
        wait(lambda: not any(w['visible'] for w in windows(tree())), 'окно закрылось')
        settle()
        measure('крестик, в трее', secs)
    finally:
        if was['visible']:
            show()
        if was['minimized']:
            wait(lambda: any(w['visible'] for w in windows(tree())), 'окно вернулось')
            u32.PostMessageW(one()['hwnd'], 0x0112, 0xF020, 0)


main()
