import { api } from "@/shared/ipc/client";

/** Largest text piece per IPC call (≤ 192 KiB in UTF-8, under the backend limit). */
export const INPUT_CHUNK = 64 * 1024;

interface Item {
  data: string;
  binary: boolean;
}

/**
 * Sends keystrokes in order. IPC calls may complete out of order, so only one
 * is in flight at a time; anything typed meanwhile is merged into the next
 * call (typing stays responsive, pastes are split into chunks).
 */
export class InputSender {
  private queue: Item[] = [];
  private busy = false;

  constructor(
    private readonly target: () => string | null,
    private readonly onBusy: () => void,
  ) {}

  send(data: string, binary: boolean): void {
    if (!data) return;
    const last = this.queue[this.queue.length - 1];
    if (last && last.binary === binary && last.data.length + data.length <= INPUT_CHUNK) last.data += data;
    else this.queue.push({ data, binary });
    void this.pump();
  }

  /** Forgets pending input (tab reconnected or closed). */
  reset(): void {
    this.queue = [];
  }

  private async pump(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      while (this.queue.length) {
        const item = this.queue[0]!;
        const piece = takeChunk(item.data);
        item.data = item.data.slice(piece.length);
        if (!item.data) this.queue.shift();
        const id = this.target();
        if (!id) continue;
        try {
          await api.terminalInput(id, piece, item.binary);
        } catch (e) {
          if ((e as { code?: string }).code === "TERMINAL_INPUT_BUSY") this.onBusy();
          this.queue = []; // never replay partial input out of context
        }
      }
    } finally {
      this.busy = false;
    }
  }
}

/** First chunk of `s` without splitting a surrogate pair. */
export function takeChunk(s: string, max = INPUT_CHUNK): string {
  if (s.length <= max) return s;
  let end = max;
  const code = s.charCodeAt(end - 1);
  if (code >= 0xd800 && code <= 0xdbff) end -= 1;
  return s.slice(0, end);
}
