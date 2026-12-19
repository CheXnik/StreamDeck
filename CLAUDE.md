# StreamDeck

Самодельный StreamDeck. Подробности по частям: программа — `app/CLAUDE.md`, прошивка — `firmware/CLAUDE.md`,
плагины (формат и SDK Deckling) — `sdk/PLUGINS.md` (по-английски: его читают сторонние разработчики).
`package.json` в корне — npm workspaces SDK, его примеров и своих плагинов (`npm install` в корне); у программы (`app/`) свой.
Свои заметки и правила работы Claude держит в папке `claude-docs/`.
Жалобы на плату или связь («не нажимается», «отвалилась», «синяя волна», «проверь журнал») разбираются по журналам:
скилл `debug-logs` (`.claude/skills/debug-logs/`).

**Коммиты — в стиле CheXnik**, кто бы их ни делал: одна строка по-английски, с маленькой буквы, начинается с глагола в прошедшем
времени (`added`, `fixed`, `rewrote`), дальше через запятую, что сделано, последнее — через `&`. Без номера версии, точки в конце
и описания ниже. Пример: `added board sleep, color equalization & bluetooth keyboard in the app with pong sync`.

@claude-docs/build.md
