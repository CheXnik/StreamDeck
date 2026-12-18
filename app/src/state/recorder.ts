// ================================================ // ЗАПИСЬ СОЧЕТАНИЯ
// Пока записывают сочетание (keys/Recorder.tsx), окно не перехватывает свои сочетания; ушли из окна или перерисовали
// редактор - запись заканчивается, системные сочетания возвращаются
let rec: { stop(): void } | null = null;

export const recording = (): boolean => !!rec;
export const setRecording = (r: { stop(): void } | null): void => { rec = r; };
export const stopRecording = (): void => { rec?.stop(); };
