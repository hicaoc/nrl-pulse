export const CIV_PREAMBLE = 0xfe;
export const CIV_TERMINATOR = 0xfd;
export const CIV_CMD_ACK = 0xfb;
export const CIV_CMD_NAK = 0xfa;

export interface CivFrame {
  toAddr: number;
  fromAddr: number;
  cmd: number;
  data: number[];
}

export function encodeFrame(
  toAddr: number,
  fromAddr: number,
  cmd: number,
  data: number[] = [],
  preambleCount = 2,
): number[] {
  const count = Math.max(2, preambleCount);
  const out: number[] = [];
  for (let i = 0; i < count; i++) out.push(CIV_PREAMBLE);
  out.push(toAddr & 0xff, fromAddr & 0xff, cmd & 0xff);
  for (const b of data) out.push(b & 0xff);
  out.push(CIV_TERMINATOR);
  return out;
}

export function encodeFrequencyBcd(hz: number, bytes = 5): number[] {
  const safeHz = Math.max(0, Math.floor(hz));
  const digits = safeHz.toString().padStart(bytes * 2, "0").slice(-(bytes * 2));
  const out: number[] = [];
  for (let i = 0; i < bytes; i++) {
    const start = digits.length - 2 - i * 2;
    const high = Number(digits[start]);
    const low = Number(digits[start + 1]);
    out.push(((high << 4) | low) & 0xff);
  }
  return out;
}

export function decodeFrequencyBcd(data: number[]): number | null {
  if (data.length !== 4 && data.length !== 5) return null;
  let multiplier = 1;
  let result = 0;
  for (const byte of data) {
    const v = byte & 0xff;
    const low = v & 0x0f;
    const high = (v >> 4) & 0x0f;
    if (low > 9 || high > 9) return null;
    result += low * multiplier;
    multiplier *= 10;
    result += high * multiplier;
    multiplier *= 10;
  }
  return result;
}

export function encodeLevelBcd(value: number): number[] {
  const clamped = Math.max(0, Math.min(255, Math.round(value)));
  const hundreds = Math.floor(clamped / 100);
  const tens = Math.floor((clamped % 100) / 10);
  const ones = clamped % 10;
  return [hundreds, (tens << 4) | ones];
}

export function decodeLevelBcd(data: number[], offset = 0): number | null {
  if (data.length - offset < 2) return null;
  const b0 = data[offset] & 0xff;
  const b1 = data[offset + 1] & 0xff;
  const d3 = (b0 >> 4) & 0x0f;
  const d2 = b0 & 0x0f;
  const d1 = (b1 >> 4) & 0x0f;
  const d0 = b1 & 0x0f;
  if (d3 > 9 || d2 > 9 || d1 > 9 || d0 > 9) return null;
  return d3 * 1000 + d2 * 100 + d1 * 10 + d0;
}

export function percentToCivLevel(percent: number): number {
  const clamped = Math.max(0, Math.min(100, percent));
  return Math.round((clamped * 255) / 100);
}

export function civLevelToPercent(raw: number): number {
  const clamped = Math.max(0, Math.min(255, raw));
  return Math.round((clamped * 100) / 255);
}

export function formatSMeter(raw: number, s9Raw = 120): string {
  const value = Math.max(0, Math.min(255, raw));
  if (value <= 0) return "S0";
  const s9 = Math.max(60, Math.min(180, s9Raw));
  if (value <= s9) {
    const s = Math.max(1, Math.min(9, Math.round((value * 9) / s9)));
    return `S${s}`;
  }
  const span = Math.max(1, 241 - s9);
  const db = Math.max(0, Math.min(60, Math.round(((value - s9) * 60) / span)));
  const roundedDb = Math.floor((db + 5) / 10) * 10;
  return roundedDb <= 0 ? "S9" : `S9+${roundedDb}`;
}

export function parseHexBytes(input: string): number[] | null {
  const cleaned = input.replace(/0x/gi, "").replace(/[^0-9A-Fa-f]/g, "");
  if (!cleaned || cleaned.length % 2 !== 0) return null;
  const out: number[] = [];
  for (let i = 0; i < cleaned.length; i += 2) {
    out.push(parseInt(cleaned.slice(i, i + 2), 16));
  }
  return out;
}

export function toHexString(bytes: number[]): string {
  return bytes.map((b) => (b & 0xff).toString(16).toUpperCase().padStart(2, "0")).join(" ");
}

export function tuneFrequency(
  startHz: number,
  segment: string,
  steps: number,
  minHz: number,
  maxHz: number,
): number {
  const step = segment.toUpperCase() === "MHZ" ? 1_000_000 : segment.toUpperCase() === "KHZ" ? 1_000 : 1;
  const next = startHz + step * steps;
  if (minHz <= maxHz) return Math.max(minHz, Math.min(maxHz, next));
  return Math.max(0, next);
}

export function frequencyParts(hz: number): [number, number, number] {
  const safe = Math.max(0, Math.floor(hz));
  const mhz = Math.floor(safe / 1_000_000);
  const khz = Math.floor((safe % 1_000_000) / 1_000);
  const unitHz = safe % 1_000;
  return [mhz, khz, unitHz];
}

export class CivFrameParser {
  private buffer: number[] = [];
  private inFrame = false;
  private prevWasPreamble = false;
  private readonly maxBodyBytes = 256;

  feed(chunk: number[]): CivFrame[] {
    const frames: CivFrame[] = [];
    for (const rawByte of chunk) {
      const byte = rawByte & 0xff;
      if (byte === CIV_PREAMBLE) {
        if (this.inFrame) {
          this.buffer = [];
          this.inFrame = false;
        }
        this.prevWasPreamble = true;
        continue;
      }
      if (!this.inFrame) {
        if (this.prevWasPreamble) {
          this.buffer = [byte];
          this.inFrame = true;
          this.prevWasPreamble = false;
        }
        continue;
      }
      if (byte === CIV_TERMINATOR) {
        const content = this.buffer;
        this.buffer = [];
        this.inFrame = false;
        this.prevWasPreamble = false;
        if (content.length >= 3) {
          frames.push({
            toAddr: content[0],
            fromAddr: content[1],
            cmd: content[2],
            data: content.slice(3),
          });
        }
      } else {
        this.buffer.push(byte);
        if (this.buffer.length > this.maxBodyBytes) {
          this.buffer = [];
          this.inFrame = false;
        }
      }
    }
    return frames;
  }

  reset(): void {
    this.buffer = [];
    this.inFrame = false;
    this.prevWasPreamble = false;
  }
}
