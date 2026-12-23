import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** 听核心发来的事件。太大的（几千首歌的曲库）只送来一个号，要再去取；取的时候别的先排队，顺序不乱。 */
export function events<T extends { kind: string }>(on: (e: T) => void) {
  const line: T[] = [];
  let busy = false;
  const run = async () => {
    if (busy) return;
    busy = true;
    for (let e = line.shift(); e; e = line.shift()) {
      const full = e.kind === 'big' ? await invoke<T | null>('take', { id: (e as unknown as { id: number }).id }).catch(() => null) : e;
      if (full) on(full);
    }
    busy = false;
  };
  return listen<T>('core', ({ payload: e }) => {
    if (!busy && e.kind !== 'big') return on(e);
    line.push(e);
    void run();
  });
}
