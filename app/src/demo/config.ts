// ================================================ // НАСТРОЙКИ ДЕМО
// Три страницы, на кнопках - все виды действий: демо показывает каждый редактор, сценарий снимков окна их проходит.
// «Индикаторы» в удержании включают и выключают светомузыку.
// Кнопка 5 «Медиа» - плагины с кодом: «Сейчас играет» Spotify (трек и обложка на колпачке, светодиод 5) и, в удержании,
// «Дописать в ежедневную заметку» Obsidian
import type { Config } from '../gen/Config';

export const DEMO_CONFIG: Config = {
  "device": {
    "port": "",
    "brightness": 180,
    "whiteBalance": [
      255,
      240,
      220
    ],
    "colorEq": 80,
    "reversed": false,
    "menuKey": 6,
    "holdMs": 400,
    "pageShowMs": 1500,
    "idle": true,
    "idleColor": "#0060ff",
    "pressFx": "wave",
    "pressColor": "#ffffff",
    "pressMs": 400,
    "sleepSec": 60
  },
  "pages": [
    {
      "name": "Медиа",
      "color": "#0060ff",
      "leds": null,
      "keys": [
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "media",
              "key": "playPause"
            }
          ],
          "hold": [],
          "release": []
        },
        {
          "label": "Копия",
          "press": [
            {
              "type": "hotkey",
              "keys": "cmd+c",
              "mode": "tap"
            }
          ],
          "tap": [],
          "hold": [],
          "release": []
        },
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "text",
              "text": "Привет, это длинный текст для проверки подписи"
            }
          ],
          "hold": [
            {
              "type": "hotkey",
              "keys": "ctrl+alt",
              "mode": "tap",
              "repeat": true
            }
          ],
          "release": []
        },
        {
          "label": "Сайт",
          "press": [],
          "tap": [
            {
              "type": "open",
              "target": "https://example.com/very/long/path"
            },
            {
              "type": "delay",
              "ms": 300
            },
            {
              "type": "run",
              "command": "say \"привет\""
            }
          ],
          "hold": [],
          "release": []
        },
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "plugin",
              "plugin": "deckling.spotify",
              "action": "nowPlaying",
              "uid": "spnow001",
              "settings": {},
              "led": 5
            }
          ],
          "hold": [
            {
              "type": "plugin",
              "plugin": "deckling.obsidian",
              "action": "daily",
              "uid": "obsday01",
              "settings": {
                "folder": "~/Documents/Заметки",
                "text": "- {{time}} кофе",
                "heading": "Журнал"
              }
            }
          ],
          "release": []
        },
        {
          "label": "",
          "press": [],
          "tap": [],
          "hold": [],
          "release": []
        }
      ]
    },
    {
      "name": "Правка",
      "color": "#00d060",
      "leds": [
        {
          "color": "#ff2020",
          "color2": "#000000",
          "pattern": "solid",
          "ms": 1000
        },
        {
          "color": "#ff8a00",
          "color2": "#000000",
          "pattern": "blink",
          "ms": 800
        },
        {
          "color": "#ffd000",
          "color2": "#0060ff",
          "pattern": "breathe",
          "ms": 1200
        },
        {
          "color": "#00d060",
          "color2": "#000000",
          "pattern": "strobe",
          "ms": 600
        },
        {
          "color": "#0060ff",
          "color2": "#000000",
          "pattern": "run",
          "ms": 1000
        }
      ],
      "keys": [
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "led",
              "led": 2,
              "mode": "toggle",
              "color": "#ff0000",
              "color2": "#000000",
              "pattern": "blink",
              "ms": 900
            }
          ],
          "hold": [
            {
              "type": "led",
              "led": 0,
              "mode": "on",
              "color": "#00d060",
              "color2": "#000000",
              "pattern": "solid",
              "ms": 1000
            }
          ],
          "release": []
        },
        {
          "label": "Индикаторы",
          "press": [
            {
              "type": "ledsAuto"
            }
          ],
          "tap": [],
          "hold": [
            {
              "type": "music",
              "mode": "toggle",
              "style": "spectrum",
              "rainbow": true,
              "color": "#a040ff",
              "gain": 50
            }
          ],
          "release": []
        },
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "lang",
              "to": "last"
            },
            {
              "type": "lang",
              "to": "com.apple.keylayout.RussianWin"
            }
          ],
          "hold": [],
          "release": []
        },
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "screenshot",
              "monitor": "mon-a",
              "to": "both"
            }
          ],
          "hold": [
            {
              "type": "screenshot",
              "monitor": "",
              "to": "both",
              "area": true
            }
          ],
          "release": []
        },
        {
          "label": "Проект",
          "press": [],
          "tap": [
            {
              "type": "plugin",
              "plugin": "deckling.claude-code",
              "action": "open",
              "uid": "clcode01",
              "settings": {
                "folder": "/Users/someone/Projects/StreamDeck",
                "terminal": "auto",
                "voice": true,
                "key": "space"
              }
            }
          ],
          "hold": [
            {
              "type": "plugin",
              "plugin": "deckling.claude-code",
              "action": "open",
              "uid": "clcode02",
              "settings": {
                "folder": "~/Projects/x",
                "terminal": "ghostty",
                "voice": true,
                "key": "space"
              }
            }
          ],
          "release": []
        },
        {
          "label": "",
          "press": [
            {
              "type": "page",
              "to": "next"
            }
          ],
          "tap": [],
          "hold": [],
          "release": []
        }
      ]
    },
    {
      "name": "Окна",
      "color": "#ff8a00",
      "leds": null,
      "keys": [
        {
          "label": "Left Half",
          "press": [],
          "tap": [
            {
              "type": "plugin",
              "plugin": "deckling.raycast",
              "action": "command",
              "uid": "rcleft01",
              "settings": {
                "command": "raycast://extensions/raycast/window-management/left-half"
              }
            }
          ],
          "hold": [],
          "release": []
        },
        {
          "label": "Set Volume",
          "press": [],
          "tap": [
            {
              "type": "plugin",
              "plugin": "deckling.raycast",
              "action": "command",
              "uid": "rcvol001",
              "settings": {
                "command": "raycast://extensions/raycast/system-actions/set-volume",
                "arg_volume": "40"
              }
            }
          ],
          "hold": [],
          "release": []
        },
        {
          "label": "Своё",
          "press": [],
          "tap": [
            {
              "type": "plugin",
              "plugin": "deckling.raycast",
              "action": "command",
              "uid": "rchello1",
              "settings": {
                "command": "raycast://script-commands/hello"
              }
            }
          ],
          "hold": [],
          "release": []
        },
        {
          "label": "",
          "press": [
            {
              "type": "hotkey",
              "keys": "cmd+shift+4",
              "mode": "down"
            }
          ],
          "tap": [],
          "hold": [],
          "release": [
            {
              "type": "hotkey",
              "keys": "cmd+shift+4",
              "mode": "up"
            }
          ]
        },
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "page",
              "to": "2"
            }
          ],
          "hold": [
            {
              "type": "page",
              "to": "first"
            }
          ],
          "release": []
        },
        {
          "label": "",
          "press": [],
          "tap": [
            {
              "type": "media",
              "key": "volumeUp"
            }
          ],
          "hold": [],
          "release": []
        }
      ]
    }
  ],
  "screenshots": {
    "folder": "",
    "name": "Скриншот %Y-%m-%d в %H.%M.%S (%N)",
    "sound": "",
    "hdr": "both"
  },
  "look": {
    "case": "#1c1f24",
    "keys": [
      "#1c1f24",
      "#c7342c",
      "#1c1f24",
      "#ecebe6",
      "#1c1f24",
      "#2a50b4"
    ],
    "sameKeys": false
  },
  "plugins": {}
};
