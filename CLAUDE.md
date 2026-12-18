# StreamDeck

Самодельный StreamDeck. Подробности по частям: программа — `app/CLAUDE.md`, прошивка — `firmware/CLAUDE.md`,
плагины (формат и SDK Deckling) — `sdk/PLUGINS.md` (по-английски: его читают сторонние разработчики).
`package.json` в корне — npm workspaces SDK, его примеров и своих плагинов (`npm install` в корне); у программы (`app/`) свой.
Свои заметки и правила работы Claude держит в папке `claude-docs/`.
Жалобы на плату или связь («не нажимается», «отвалилась», «синяя волна», «проверь журнал») разбираются по журналам:
скилл `debug-logs` (`.claude/skills/debug-logs/`).

@claude-docs/build.md
