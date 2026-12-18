// ================================================ // RAYCAST: ВСТРОЕННЫЕ КОМАНДЫ
// Своего списка команд Raycast наружу не отдаёт (его базы зашифрованы), поэтому список снят с кода самого Raycast
// скриптом claude-docs/raycast-builtins.py (Raycast 2.18, macOS): ссылка встроенной команды -
// raycast://extensions/raycast/<расширение>/<команда>, расширение - его заголовок через дефис, команда - deeplinkName
// или заголовок через дефис. Команды только для Windows, служебные, импорт и настройки убраны.
// Вышел новый Raycast - прогнать скрипт и заменить RAYCAST (до 0.17.0 этот список жил в окне программы).

/** [команда в ссылке, название, [[аргумент, подсказка, 1 - обязательный]]] */
export type RaycastBuiltin = [string, string, [string, string, number?][]?];
/** [расширение в ссылке, название, значок (images/<значок>.svg), слова для поиска, команды] */
export type RaycastGroup = [string, string, string, string, RaycastBuiltin[]];

export const RAYCAST: RaycastGroup[] = [
  ['window-management', 'Window Management', 'window', 'окна окно размер половина экран', [
    ['maximize', 'Maximize'], ['restore', 'Restore'], ['minimize', 'Minimize'], ['minimize-on-this-display', 'Minimize on This Display'],
    ['maximize-height', 'Maximize Height'], ['maximize-width', 'Maximize Width'], ['almost-maximize', 'Almost Maximize'],
    ['reasonable-size', 'Reasonable Size'], ['resize-window', 'Resize Window', [['width', 'Width', 1], ['height', 'Height', 1]]],
    ['center', 'Center'], ['center-half', 'Center Half'], ['left-half', 'Left Half'], ['right-half', 'Right Half'], ['top-half', 'Top Half'],
    ['bottom-half', 'Bottom Half'], ['first-third', 'First Third'], ['center-third', 'Center Third'], ['last-third', 'Last Third'],
    ['first-two-thirds', 'First Two Thirds'], ['center-two-thirds', 'Center Two Thirds'], ['last-two-thirds', 'Last Two Thirds'],
    ['first-three-fourths', 'First Three Fourths'], ['center-three-fourths', 'Center Three Fourths'], ['last-three-fourths', 'Last Three Fourths'],
    ['top-third', 'Top Third'], ['middle-third', 'Middle Third'], ['bottom-third', 'Bottom Third'], ['top-two-thirds', 'Top Two Thirds'],
    ['bottom-two-thirds', 'Bottom Two Thirds'], ['top-first-fourth', 'Top First Fourth'], ['top-second-fourth', 'Top Second Fourth'],
    ['top-third-fourth', 'Top Third Fourth'], ['top-last-fourth', 'Top Last Fourth'], ['top-three-fourths', 'Top Three Fourths'],
    ['bottom-three-fourths', 'Bottom Three Fourths'], ['top-center-two-thirds', 'Top Center Two Thirds'],
    ['bottom-center-two-thirds', 'Bottom Center Two Thirds'], ['first-fourth', 'First Fourth'], ['second-fourth', 'Second Fourth'],
    ['third-fourth', 'Third Fourth'], ['last-fourth', 'Last Fourth'], ['top-left-sixth', 'Top Left Sixth'], ['top-center-sixth', 'Top Center Sixth'],
    ['top-right-sixth', 'Top Right Sixth'], ['bottom-left-sixth', 'Bottom Left Sixth'], ['bottom-center-sixth', 'Bottom Center Sixth'],
    ['bottom-right-sixth', 'Bottom Right Sixth'], ['move-left', 'Move Left'], ['move-right', 'Move Right'], ['move-top', 'Move Top'],
    ['move-bottom', 'Move Bottom'], ['move-window', 'Move Window', [['position', '100,100', 1]]],
    ['move-to-previous-space', 'Move to Previous Space'], ['move-to-next-space', 'Move to Next Space'],
    ['switch-to-previous-space', 'Switch to Previous Space'], ['switch-to-next-space', 'Switch to Next Space'],
    ['move-to-previous-display', 'Move to Previous Display'], ['move-to-next-display', 'Move to Next Display'],
    ['top-left-quarter', 'Top Left Quarter'], ['top-right-quarter', 'Top Right Quarter'], ['bottom-left-quarter', 'Bottom Left Quarter'],
    ['bottom-right-quarter', 'Bottom Right Quarter'], ['make-smaller', 'Make Smaller'], ['make-larger', 'Make Larger'],
    ['toggle-fullscreen', 'Toggle Fullscreen'],
  ]],
  ['system-actions', 'System Actions', 'power', 'система звук громкость сон блокировка выключить', [
    ['dismiss-notifications', 'Dismiss Notifications'], ['eject-all-disks', 'Eject All Disks'], ['open-trash', 'Open Trash'],
    ['empty-trash', 'Empty Trash'], ['hide-all-apps-except-frontmost', 'Hide All Apps Except Frontmost'], ['lock-screen', 'Lock Screen'],
    ['log-out', 'Log Out'], ['quit-all-apps', 'Quit All Apps'], ['quit-all-apps-except-frontmost', 'Quit All Apps Except Frontmost'],
    ['restart-frontmost-app', 'Restart Frontmost App'], ['restart', 'Restart'], ['set-volume', 'Set Volume', [['volume', 'Volume (0-100)', 1]]],
    ['set-volume-to-0', 'Set Volume to 0%'], ['set-volume-to-25', 'Set Volume to 25%'], ['set-volume-to-50', 'Set Volume to 50%'],
    ['set-volume-to-75', 'Set Volume to 75%'], ['set-volume-to-100', 'Set Volume to 100%'], ['play-pause', 'Play / Pause'],
    ['next-track', 'Next Track'], ['previous-track', 'Previous Track'], ['show-desktop', 'Show Desktop'], ['show-screen-saver', 'Show Screen Saver'],
    ['shut-down', 'Shut Down'], ['sleep', 'Sleep'], ['sleep-displays', 'Sleep Displays'], ['toggle-bluetooth', 'Toggle Bluetooth'],
    ['toggle-hidden-files', 'Toggle Hidden Files'], ['toggle-mute', 'Toggle Mute'], ['toggle-stage-manager', 'Toggle Stage Manager'],
    ['toggle-system-appearance', 'Toggle System Appearance'], ['turn-volume-down', 'Turn Volume Down'], ['turn-volume-up', 'Turn Volume Up'],
    ['unhide-all-hidden-apps', 'Unhide All Hidden Apps'],
  ]],
  ['ai', 'AI', 'sparkles', 'ии нейросеть чат', [
    ['ai-chat', 'AI Chat'], ['quick-ai', 'Quick AI'], ['search-ai-commands', 'Search AI Commands'], ['quick-fix', 'Quick Fix'],
  ]],
  ['screen-awareness', 'Screen Awareness', 'eye', 'ии экран скриншот', [
    ['send-selected-text-to-ai', 'Send Selected Text to AI'], ['send-screen-to-ai', 'Send Screen to AI'],
    ['send-screen-area-to-ai', 'Send Screen Area to AI'], ['send-window-to-ai', 'Send Window to AI'], ['send-element-to-ai', 'Send Element to AI'],
    ['send-focused-window-to-ai', 'Send Focused Window to AI'],
  ]],
  ['dictation', 'Dictation', 'mic', 'диктовка голос речь', [
    ['dictate', 'Dictate'], ['dictate-to-ai', 'Dictate to AI'], ['dictate-to-note', 'Dictate to Note'],
    ['get-last-transcription', 'Get Last Transcription'], ['add-word-to-vocabulary', 'Add Word to Vocabulary', [['word', 'Word']]],
    ['finish-dictation', 'Finish Dictation'], ['cancel-dictation', 'Cancel Dictation'],
  ]],
  ['clipboard-history', 'Clipboard History', 'paste', 'буфер обмена вставить', [
    ['clipboard-history', 'Clipboard History'], ['paste-sequentially', 'Paste Sequentially'], ['reset-paste-sequence', 'Reset Paste Sequence'],
  ]],
  ['emoji-symbols', 'Emoji & Symbols', 'smile', 'эмодзи смайлы символы', [
    ['search-emoji-symbols', 'Search Emoji & Symbols'],
  ]],
  ['raycast-focus', 'Raycast Focus', 'target', 'фокус концентрация', [
    ['start-focus-session', 'Start Focus Session'], ['toggle-focus-session', 'Toggle Focus Session'], ['pause-focus-session', 'Pause Focus Session'],
    ['resume-focus-session', 'Resume Focus Session'], ['complete-focus-session', 'Complete Focus Session'],
  ]],
  ['raycast-notes', 'Raycast Notes', 'note', 'заметки', [
    ['raycast-notes', 'Raycast Notes'], ['search-notes', 'Search Notes'], ['create-note', 'Create Note'], ['create-daily-note', 'Create Daily Note'],
  ]],
  ['screenshots', 'Screenshots', 'screenshot', 'скриншоты снимки', [
    ['search-screenshots', 'Search Screenshots'], ['paste-latest-screenshot', 'Paste Latest Screenshot'],
  ]],
  ['navigation', 'Navigation', 'search', 'окна меню навигация', [
    ['switch-windows', 'Switch Windows'], ['search-menu-bar-items', 'Search Menu Bar Items'],
  ]],
  ['file-search', 'File Search', 'folder', 'файлы поиск', [
    ['search-files', 'Search Files'], ['open-in-finder', 'Open in Finder'],
  ]],
  ['snippets', 'Snippets', 'text', 'сниппеты шаблоны текст', [
    ['search-snippets', 'Search Snippets'],
  ]],
  ['quicklinks', 'Quicklinks', 'open', 'ссылки', [
    ['search-quicklinks', 'Search Quicklinks'],
  ]],
  ['calendar', 'Calendar', 'calendar', 'календарь встречи', [
    ['my-schedule', 'My Schedule'], ['create-event', 'Create Event'],
  ]],
  ['calculator', 'Calculator', 'raycast', 'калькулятор погода', [
    ['calculator', 'Calculator'], ['weather', 'Weather'],
  ]],
  ['translator', 'Translator', 'raycast', 'перевод переводчик', [
    ['translate', 'Translate'],
  ]],
  ['dictionary', 'Dictionary', 'raycast', 'словарь', [
    ['define-word', 'Define Word', [['word', 'Word']]],
  ]],
  ['raycast', 'Raycast', 'raycast', 'raycast', [
    ['quit-raycast', 'Quit Raycast'], ['settings', 'Settings'], ['confetti', 'Confetti'], ['switch-theme', 'Switch Theme'], ['store', 'Store'],
    ['open-camera', 'Open Camera'],
  ]],
];
