// ================================================ // ИМЯ ФАЙЛА СКРИНШОТА
// Как его сделает программа (shot::file_name): %Y %m %d %H %M %S - дата и время, %N - номер монитора

export function shotName(pattern: string, n: number, d = new Date()): string {
  const z = (v: number) => String(v).padStart(2, '0');
  const map: Record<string, string | number> = { Y: d.getFullYear(), m: z(d.getMonth() + 1), d: z(d.getDate()), H: z(d.getHours()), M: z(d.getMinutes()), S: z(d.getSeconds()), N: n, '%': '%' };
  const s = (pattern || '').replace(/%(.)/g, (all, c: string) => c in map ? String(map[c]) : all)
    .replace(/[\\/:*?"<>|\x00-\x1f]/g, '-').trim().replace(/[. ]+$/, '');
  return (s || 'Скриншот') + '.png';
}
