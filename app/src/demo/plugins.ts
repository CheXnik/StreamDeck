// ================================================ // ПЛАГИНЫ ДЕМО
// Установлены настоящие Obsidian и Spotify из ../plugins (их манифесты и значки): программы нет, поэтому манифест
// в PluginInfo переводит этот файл - упрощённо, как plugins.rs (тексты по-русски, разрешения словами).
// «Установить из файла…» в демо предлагает вымышленный плагин «Созвоны» - с разрешением keyboard, чтобы было видно
// предупреждение в окне установки
import type { PluginField } from '../gen/PluginField';
import type { PluginInfo } from '../gen/PluginInfo';
import type { PluginPreview } from '../gen/PluginPreview';
import { MAC } from '../lib/platform';
import obsidianIcon from '../../../plugins/obsidian/icon.svg?raw';
import obsidian from '../../../plugins/obsidian/manifest.json?raw';
import spotifyIcon from '../../../plugins/spotify/icon.svg?raw';
import spotify from '../../../plugins/spotify/manifest.json?raw';

type Text = string | Record<string, string>;
type Step = { type: string };
interface ManifestField { key: string; type: string; label: Text; hint?: Text; required?: boolean; default?: PluginField['default']; placeholder?: Text; multiline?: boolean;
  min?: number; max?: number; step?: number; unit?: Text; options?: { value: string; label: Text; hint?: Text }[] | { list: string }; custom?: boolean; extensions?: string[]; os?: string[] }
interface Manifest { id: string; name: Text; version: string; os: ('mac' | 'windows')[]; description?: Text; author?: string; homepage?: string; color?: string;
  app?: { name: string; bundleId?: string }; permissions?: string[];
  actions: { id: string; name: Text; description?: Text; os?: string[]; fields?: ManifestField[]; run?: Step[] | { mac?: Step[]; windows?: Step[] } }[] }

const OS = MAC ? 'mac' : 'windows';
const t = (x: Text | undefined): string | null => (x === undefined ? null : typeof x === 'string' ? x : x.ru || x.en || Object.values(x)[0] || null);
const svg = (s: string) => 'data:image/svg+xml;base64,' + btoa(String.fromCharCode(...new TextEncoder().encode(s)));

function words(m: Manifest, p: string): PluginInfo['permissions'][number] {
  if (p === 'keyboard') return { id: p, text: 'Нажимать клавиши и печатать текст в любой программе', warn: 'Это столько же, сколько может человек за клавиатурой' };
  if (p === 'shell') return { id: p, text: 'Выполнять команды на этом компьютере', warn: 'Это полный доступ к файлам и программам' };
  const [kind, rest = ''] = p.split(/:(.*)/s);
  if (kind === 'open') return { id: p, text: 'Открывать ссылки ' + rest + '://', warn: null };
  if (kind === 'applescript') return { id: p, text: 'Управлять программой ' + (m.app?.bundleId === rest ? m.app.name : rest), warn: null };
  if (kind === 'net') return { id: p, text: 'Обращаться к ' + rest, warn: null };
  return { id: p, text: p, warn: null };
}

function info(json: string, icon: string): PluginInfo {
  const m = JSON.parse(json) as Manifest;
  return {
    id: m.id, name: t(m.name)!, version: m.version, description: t(m.description), author: m.author || null, homepage: m.homepage || null,
    color: m.color || null, icon: svg(icon), os: m.os, app: m.app?.name || null, problem: null,
    permissions: (m.permissions || []).map(p => words(m, p)),
    actions: m.actions.map(a => {
      const steps = Array.isArray(a.run) ? a.run : a.run?.[OS];
      return {
        id: a.id, name: t(a.name)!, description: t(a.description), icon: null,
        here: (a.os || m.os).includes(OS) && !!steps, keyboard: !!steps?.some(s => s.type === 'hotkey' || s.type === 'text'),
        fields: (a.fields || []).filter(f => !f.os || f.os.includes(OS)).map(f => ({
          key: f.key, type: f.type, label: t(f.label)!, hint: t(f.hint), required: !!f.required, default: f.default ?? null, placeholder: t(f.placeholder),
          multiline: !!f.multiline, min: f.min ?? null, max: f.max ?? null, step: f.step ?? null, unit: t(f.unit),
          options: Array.isArray(f.options) ? f.options.map(o => ({ value: o.value, label: t(o.label)!, hint: t(o.hint) })) : [],
          custom: !!f.custom, extensions: f.extensions || [],
        })),
      };
    }),
  };
}

export const DEMO_PLUGINS: PluginInfo[] = [info(obsidian, obsidianIcon), info(spotify, spotifyIcon)];

/** Чужой плагин из файла: только шаблоны с сочетаниями клавиш - поэтому разрешение keyboard и предупреждение */
const MEETINGS_ICON = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><defs><linearGradient id="b" x2="0" y2="1"><stop offset="0" stop-color="#5aa9ff"/><stop offset="1" stop-color="#1f6fe0"/></linearGradient></defs>
<rect width="128" height="128" rx="28" fill="url(#b)"/><rect x="26" y="42" width="54" height="44" rx="10" fill="#fff"/><path d="M84 56l20-12v40L84 72z" fill="#fff"/></svg>`;

export const DEMO_FILE = '~/Downloads/meetings-1.0.0.deckling';

export const DEMO_MEETINGS: PluginPreview = {
  installed: null,
  added: ['keyboard'],
  plugin: info(JSON.stringify({
    id: 'com.example.meetings', name: { en: 'Meetings', ru: 'Созвоны' }, version: '1.0.0', os: ['mac', 'windows'], author: 'Иван Петров',
    description: { ru: 'Микрофон, камера и выход из встречи одной кнопкой' }, permissions: ['keyboard'],
    actions: [
      { id: 'mic', name: { ru: 'Микрофон вкл/выкл' }, run: [{ type: 'hotkey', keys: 'cmd+shift+a' }] },
      { id: 'cam', name: { ru: 'Камера вкл/выкл' }, run: [{ type: 'hotkey', keys: 'cmd+shift+v' }] },
      { id: 'leave', name: { ru: 'Выйти из встречи' }, fields: [{ key: 'keys', type: 'hotkey', label: { ru: 'Сочетание' }, default: 'cmd+w' }], run: [{ type: 'hotkey', keys: '{{keys}}' }] },
    ],
  }), MEETINGS_ICON),
};
