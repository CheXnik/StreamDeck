// ================================================ // SPOTIFY: КОД ПЛАГИНА
// Пауза, треки, громкость - шаблоны в manifest.json (на macOS - AppleScript Spotify, на Windows - медиаклавиши).
// Здесь - то, для чего нужен код:
//   - «Сейчас играет»: название трека и обложка на колпачке, светодиод горит, пока играет. На macOS - AppleScript самого
//     Spotify (без входа), на Windows - Web API: вход в аккаунт на карточке плагина («Войти»);
//   - список плейлистов для «Включить плейлист» (Web API, на обеих системах; без входа ссылку можно вставить самому);
//   - «Включить плейлист» на Windows (на macOS это делает шаблон).
// Вход - приложение StreamDeck на developer.spotify.com (его Client ID - в manifest.json, адрес возврата
// http://127.0.0.1:47391/callback зарегистрирован в нём). Человеку - только «Войти». Spotify пускает в приложение личного
// уровня (Personal) не больше 5 аккаунтов: остальным он отвечает 403 «не зарегистрирован» - так и говорим.
import { action, definePlugin, sd, SdError, type InstanceContext, type Option } from '@deckling/sdk';

const SPOTIFY = 'com.spotify.client';
const GREEN = '#1db954';
const ru = sd.lang === 'ru';
const say = (r: string, e: string): string => (ru ? r : e);

type Track = { title: string; playing: boolean; art?: string };

// ---------- macOS: AppleScript Spotify ----------
async function trackMac(): Promise<Track | undefined> {
  const out = await sd.applescript(SPOTIFY,
    'if player state is stopped then return ""\n' +
    'set t to current track\n' +
    'return (name of t) & linefeed & (player state as text) & linefeed & (artwork url of t)');
  if (!out) return undefined;
  const [title = '', state = '', art = ''] = out.split('\n');
  return { title, playing: state === 'playing', art: art || undefined };
}

// ---------- Web API ----------
class SignIn extends SdError {}

async function api<T>(path: string, init: { method?: string; body?: string } = {}): Promise<T | undefined> {
  const token = await sd.oauth.token('account');
  if (!token) throw new SignIn(say('Войди в Spotify на вкладке «Плагины»', 'Sign in to Spotify in the Plugins tab'), 'permission');
  const headers: Record<string, string> = { authorization: `Bearer ${token}` };
  if (init.body) headers['content-type'] = 'application/json';
  const res = await sd.fetch(`https://api.spotify.com/v1${path}`, { ...init, headers });
  if (res.status === 204) return undefined;
  if (res.ok) return (await res.text()) ? res.json<T>() : undefined;
  if (res.status === 401) throw new SignIn(say('Spotify не пускает: войди заново на вкладке «Плагины»', 'Spotify refused: sign in again in the Plugins tab'), 'permission');
  if (res.status === 403) {
    const body = await res.text();
    if (/not.*registered|developer dashboard/i.test(body)) {
      throw new SdError(say('Spotify не пускает этот аккаунт в приложение StreamDeck', 'Spotify does not let this account into the StreamDeck app'), 'permission');
    }
    throw new SdError(say('Spotify разрешает это только с Premium', 'Spotify allows this with Premium only'));
  }
  if (res.status === 404 && path.startsWith('/me/player')) {
    throw new SdError(say('Нет устройства, где играет Spotify: открой Spotify и включи что-нибудь', 'No device is playing Spotify: open it and play something'));
  }
  throw new SdError(`Spotify: ${res.status}`);
}

type Playing = { is_playing: boolean; item?: { name: string; album?: { images: { url: string; width: number }[] } } };

async function trackWeb(): Promise<Track | undefined> {
  const data = await api<Playing>('/me/player/currently-playing');
  if (!data?.item) return undefined;
  // самая маленькая обложка не меньше 64 px: на колпачке больше и не нужно
  const art = [...(data.item.album?.images ?? [])].sort((a, b) => a.width - b.width).find(i => i.width >= 64)?.url;
  return { title: data.item.name, playing: data.is_playing, art };
}

// ---------- обложки ----------
// Адреса обложек i.scdn.co различаются размером по началу хэша: 640 px -> 300 px, чтобы картинка была меньше 256 КБ
const covers = new Map<string, string | null>();
async function cover(url: string | undefined): Promise<string | null> {
  if (!url) return null;
  const small = url.replace('/ab67616d0000b273', '/ab67616d00001e02');
  if (covers.has(small)) return covers.get(small)!;
  let image: string | null = null;
  try {
    const res = await sd.fetch(small);
    if (res.ok) image = sd.toDataUrl(await res.bytes(), 'image/jpeg');
  } catch (e) {
    sd.log.warn('обложка не загрузилась:', e);
  }
  if (covers.size > 30) covers.delete(covers.keys().next().value!);
  covers.set(small, image);
  return image;
}

async function show(ctx: InstanceContext): Promise<void> {
  let track: Track | undefined;
  try {
    track = sd.os === 'mac' ? await trackMac() : await trackWeb();
  } catch (e) {
    if (e instanceof SignIn) {
      // без входа на Windows - подсказка прямо на кнопке, а не ошибка каждые несколько секунд
      ctx.setState({ title: e.message, image: null, on: false });
      return;
    }
    if (!(e instanceof SdError && e.code === 'not-running')) throw e;
  }
  if (!track) {
    ctx.setState(null); // Spotify не запущен или ничего не играет: на кнопке её обычная подпись
    return;
  }
  let image = await cover(track.art);
  try {
    ctx.setState({ title: track.title, image, on: track.playing, color: GREEN });
  } catch {
    image = null; // картинка не подошла (слишком большая) - без неё
    ctx.setState({ title: track.title, image, on: track.playing, color: GREEN });
  }
}

// ---------- плейлисты ----------
type Page<T> = { items: T[]; next: string | null };
type Playlist = { uri: string; name: string; tracks?: { total: number }; owner?: { display_name?: string } };

async function playlists(): Promise<Option[]> {
  let page: Page<Playlist> | undefined;
  try {
    page = await api<Page<Playlist>>('/me/playlists?limit=50');
  } catch (e) {
    if (e instanceof SignIn) {
      throw new SdError(say('Чтобы выбрать из списка, войди в Spotify на вкладке «Плагины» — или вставь ссылку сам',
        'To pick from the list, sign in to Spotify in the Plugins tab, or paste a link yourself'));
    }
    throw e;
  }
  return (page?.items ?? []).filter(Boolean).map(p => ({
    value: p.uri,
    label: p.name,
    hint: p.tracks ? say(`${p.tracks.total} треков`, `${p.tracks.total} tracks`) : undefined,
  }));
}

/** spotify:playlist:… или ссылка open.spotify.com/playlist/… -> spotify:playlist:… */
function uri(raw: string): string {
  const m = /open\.spotify\.com\/(?:intl-[a-z]+\/)?(playlist|album|artist|track|show|episode)\/([A-Za-z0-9]+)/.exec(raw);
  return m ? `spotify:${m[1]}:${m[2]}` : raw.trim();
}

export default definePlugin({
  actions: {
    nowPlaying: action({
      // нажатие - шаблоном (пауза / играть), здесь только показ
      appear: ctx => ctx.every(sd.os === 'mac' ? 2000 : 3000, () => show(ctx)),
    }),
    // на macOS включает шаблон; на Windows шаблона нет - Web API
    play: action<{ uri: string }>({
      async run(ctx) {
        const target = uri(ctx.settings.uri);
        const body = target.startsWith('spotify:track:') || target.startsWith('spotify:episode:') ? { uris: [target] } : { context_uri: target };
        await api('/me/player/play', { method: 'PUT', body: JSON.stringify(body) });
      },
    }),
  },
  lists: { playlists },
});
