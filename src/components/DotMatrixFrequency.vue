<script setup lang="ts">
import { computed } from "vue";
import { frequencyParts } from "@/lib/rig/civCodec";

const props = withDefaults(
  defineProps<{
    frequencyHz: number;
    mainColor?: string;
    tuningSegment: "MHz" | "kHz" | "Hz";
    rightAligned?: boolean;
  }>(),
  {
    mainColor: "#ffbc1a",
    rightAligned: true,
  },
);

const emit = defineEmits<{
  (e: "select-segment", segment: "MHz" | "kHz" | "Hz"): void;
  (e: "wheel-tune", deltaSteps: number): void;
}>();

const DOT_5X7: Record<string, string[]> = {
  "0": ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
  "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
  "2": ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
  "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
  "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
  "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
  "6": ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
  "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
  "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
  "9": ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
  " ": ["00000", "00000", "00000", "00000", "00000", "00000", "00000"],
};
const DOT_DEC = ["00", "00", "00", "00", "00", "11", "11"];

interface DotCell {
  key: string;
  x: number;
  y: number;
  on: boolean;
  color: string;
}

const layout = computed(() => {
  const [mhz, khz, hz] = frequencyParts(props.frequencyHz);
  const mhzStr = String(mhz).padStart(mhz >= 100 ? 3 : 2, " ") + ".";
  const khzStr = String(khz).padStart(3, "0") + ".";
  const hzStr = String(hz).padStart(3, "0");

  const segDefs: Array<{ seg: "MHz" | "kHz" | "Hz"; text: string }> = [
    { seg: "MHz", text: mhzStr },
    { seg: "kHz", text: khzStr },
    { seg: "Hz", text: hzStr },
  ];

  // Calculate total columns (1 unit = dot pitch)
  const cells: DotCell[] = [];
  const hitAreas: Array<{ seg: "MHz" | "kHz" | "Hz"; x: number; w: number }> = [];
  let col = 0;

  for (let sIdx = 0; sIdx < segDefs.length; sIdx++) {
    const def = segDefs[sIdx];
    const segStartCol = col;
    const isSel = props.tuningSegment === def.seg;
    const litColor = isSel ? "#ffffff" : props.mainColor;

    for (let i = 0; i < def.text.length; i++) {
      const ch = def.text[i];
      const bitmap = ch === "." ? DOT_DEC : (DOT_5X7[ch] ?? DOT_5X7[" "]);
      const charCols = bitmap[0].length;
      for (let r = 0; r < 7; r++) {
        for (let c = 0; c < charCols; c++) {
          const on = bitmap[r][c] === "1";
          cells.push({
            key: `${def.seg}-${i}-${r}-${c}`,
            x: col + c,
            y: r,
            on,
            color: on ? litColor : "#171f26",
          });
        }
      }
      col += charCols + 1;
    }

    hitAreas.push({ seg: def.seg, x: segStartCol, w: col - segStartCol });
  }

  return {
    totalCols: Math.max(1, col - 1),
    cells,
    hitAreas,
  };
});

function onWheel(event: WheelEvent) {
  event.preventDefault();
  const dir = event.deltaY < 0 ? 1 : -1;
  const mult = event.shiftKey ? 10 : 1;
  emit("wheel-tune", dir * mult);
}
</script>

<template>
  <div class="dm-wrap" :class="{ right: rightAligned }" @wheel="onWheel">
    <svg
      class="dm-svg"
      :viewBox="`0 0 ${layout.totalCols} 7`"
      preserveAspectRatio="xMaxYMid meet"
      role="img"
      aria-label="Frequency readout"
    >
      <rect
        v-for="cell in layout.cells"
        :key="cell.key"
        :x="cell.x + 0.1"
        :y="cell.y + 0.1"
        width="0.8"
        height="0.8"
        rx="0.16"
        :fill="cell.color"
      />
      <rect
        v-for="area in layout.hitAreas"
        :key="`hit-${area.seg}`"
        :x="area.x"
        y="0"
        :width="area.w"
        height="7"
        fill="transparent"
        style="cursor: pointer"
        @click="emit('select-segment', area.seg)"
      />
    </svg>
    <span class="dm-unit">MHz</span>
  </div>
</template>

<style scoped>
.dm-wrap {
  display: flex;
  align-items: flex-end;
  justify-content: center;
  gap: 8px;
  width: 100%;
  user-select: none;
}
.dm-wrap.right {
  justify-content: flex-end;
}
.dm-svg {
  height: clamp(36px, 4.4vw, 50px);
  width: auto;
  max-width: calc(100% - 38px);
  display: block;
}
.dm-unit {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px;
  font-weight: 700;
  color: #6b7688;
  padding-bottom: 3px;
  flex-shrink: 0;
}
</style>
