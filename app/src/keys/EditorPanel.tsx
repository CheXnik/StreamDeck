// ================================================ // «КНОПКИ», СПРАВА
// Открыт «Цвет пластика» - он; кнопка не выбрана - все шесть списком; выбрана - её редактор. Рисует детей #editor
import { LookPanel } from '../deck/LookPanel';
import { key, lookOpen } from '../state/ui';
import { KeyEditor } from './KeyEditor';
import { KeyList } from './KeyList';
import './editor.css';

export function EditorPanel() {
  if (lookOpen.value) return <div class="scroll" key="look"><LookPanel /></div>;
  if (!key.value) return <KeyList />;
  return <KeyEditor />;
}
