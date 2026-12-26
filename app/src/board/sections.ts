// ================================================ // РАЗДЕЛЫ «ПЛАТЫ»
// Слева - список разделов группами со значком на цветной плитке, справа - открытый раздел. Камера показывает то,
// что настраивают (view - ракурс 3D-вида). Содержимое разделов - board/sections/*.tsx, значение в списке - sectionValue
import type { ViewName } from '../deck/types';

export interface SectionMeta {
  id: string;
  name: string;
  icon: string;
  view: ViewName;          // ракурс модели, пока открыт раздел
  group?: string;          // заголовок группы над разделом
  badge: [string, string]; // цвет плитки под значком, как в «Системных настройках»: [сверху, снизу]
  words: string;           // по каким словам его ищут
}

export const SECTIONS: SectionMeta[] = [
  { id: 'link', name: 'Подключение', icon: 'usb', view: 'usb', group: 'Плата', badge: ['#3fb0ff', '#0a72ea'], words: 'порт usb кабель связь подключить' },
  { id: 'bt', name: 'Bluetooth', icon: 'bt', view: 'home', badge: ['#4c9dff', '#1566f2'], words: 'блютуз беспроводная клавиатура' },
  { id: 'fw', name: 'Прошивка', icon: 'chip', view: 'inside', badge: ['#5fd38a', '#27a65a'], words: 'обновить прошить прошивка версия сборка' },
  { id: 'sleep', name: 'Сон', icon: 'moon', view: 'home', badge: ['#8d80fa', '#5c4ce2'], words: 'спать усыпить разбудить' },
  { id: 'keys', name: 'Кнопки', icon: 'keys', view: 'top', badge: ['#9a9fa5', '#666b71'], words: 'удержание задержка мс кнопка меню' },
  { id: 'strip', name: 'Яркость', icon: 'sun', view: 'strip', group: 'Лента', badge: ['#ffc947', '#f59c0c'], words: 'свет светодиоды лента номер страницы волна' },
  { id: 'fx', name: 'Эффект нажатия', icon: 'zap', view: 'strip', badge: ['#ff7a98', '#ee3868'], words: 'анимация нажатие свет волна' },
  { id: 'color', name: 'Точность цветов', icon: 'palette', view: 'strip', badge: ['#cb85ff', '#9242ea'], words: 'баланс белого цвета калибровка палитра' },
  { id: 'shots', name: 'Скриншоты', icon: 'screenshot', view: 'home', group: 'Программа', badge: ['#45d8c8', '#13a796'], words: 'снимок экрана скриншот папка звук hdr sdr' },
  { id: 'ui', name: 'Оформление', icon: 'window', view: 'home', badge: ['#8592ff', '#515de9'], words: 'прозрачность стекло размытие окно тема' },
  { id: 'app', name: 'Запуск и версия', icon: 'power', view: 'home', badge: ['#9a9fa5', '#666b71'], words: 'автозапуск запуск версия журнал настройки' },
];

export const sectionMeta = (id: string): SectionMeta | undefined => SECTIONS.find(s => s.id === id);
