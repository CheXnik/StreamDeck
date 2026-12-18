// ================================================ // «ПЛАТА» → «ЗАПУСК И ВЕРСИЯ»
import { invoke } from '../../api/tauri';
import { MAC } from '../../lib/platform';
import { autostart, info } from '../../state/app';
import { toast } from '../../ui/toast';
import { Toggle } from '../../ui/controls';
import type { SectionBody } from '../grouped';

/** Запуск при входе в систему: не вышло - галочка возвращается как была */
function setAutostart(v: boolean): void {
  invoke('set_autostart', { on: v }).then(() => { autostart.value = v; }).catch(e => {
    toast(String(e));
    const sw = document.getElementById('autoSw') as HTMLInputElement | null;
    if (sw) sw.checked = autostart.peek();
  });
}

export function secApp(): SectionBody {
  const i = info.value;
  return [null,
    <Toggle label="Запускать при входе в систему" hint="Сразу в трей, без окна" value={autostart.value} id="autoSw" onChange={setAutostart} />,
    <p class="hint">Закрытое окно не выключает программу: она работает в трее. Выход — через меню иконки в трее.</p>,
    <hr />,
    <dl class="kv"><dt>Версия</dt><dd>{i.version}</dd><dt>Настройки</dt><dd>{i.configPath}</dd></dl>,
    MAC && <p class="hint">Чтобы кнопки могли нажимать клавиши, macOS попросит разрешение: Системные настройки → Конфиденциальность и безопасность → Универсальный доступ → StreamDeck.</p>];
}
