import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

export interface MemoryFact {
  key: string;
  value: string;
  category: string;
  updatedAt: string;
}

export interface RoutineStep {
  tool: string;
  args: Record<string, unknown>;
}

export interface RoutineDefinition {
  id: string;
  name: string;
  triggers: string[];
  steps: RoutineStep[];
  replyZh: string;
  replyVi: string;
}

export interface MemoryStoreData {
  facts: MemoryFact[];
  routines: RoutineDefinition[];
}

export const DEFAULT_ROUTINES: RoutineDefinition[] = [
  {
    id: "work_mode",
    name: "Chế độ làm việc",
    triggers: ["vào chế độ làm việc", "chế độ làm việc", "bắt đầu làm việc", "bật chế độ code"],
    steps: [
      { tool: "open_application", args: { app_name: "vscode" } },
      { tool: "open_application", args: { app_name: "chrome" } },
      { tool: "play_youtube", args: { query: "nhạc không lời cổ phong tập trung làm việc", index: 1 } }
    ],
    replyZh: "谨遵主命，已为开启专注工作阵法。",
    replyVi: "Tuân lệnh chủ nhân, đã mở chế độ làm việc tập trung (VS Code, Chrome, nhạc cổ phong)."
  },
  {
    id: "relax_mode",
    name: "Chế độ thư giãn",
    triggers: ["vào chế độ thư giãn", "chế độ thư giãn", "nghỉ ngơi nghe nhạc", "chế độ nghỉ ngơi"],
    steps: [
      { tool: "set_volume", args: { action: "down", steps: 2 } },
      { tool: "play_youtube", args: { query: "nhạc cổ phong thư giãn êm dịu", index: 1 } }
    ],
    replyZh: "已为主人备好清音雅乐，请安心休憩。",
    replyVi: "Đã chuẩn bị nhạc cổ phong êm dịu cho chủ nhân thư giãn."
  },
  {
    id: "clean_desktop",
    name: "Dọn gọn màn hình",
    triggers: ["dọn gọn màn hình", "thu gọn tất cả cửa sổ", "ẩn hết cửa sổ", "về màn hình chính"],
    steps: [{ tool: "keyboard_action", args: { action: "press_keys", keys: "win+d" } }],
    replyZh: "已为主人收拢诸窗，清净桌面。",
    replyVi: "Đã thu gọn tất cả cửa sổ về màn hình chính."
  }
];

function normalizeText(input: string): string {
  return (input ?? "")
    .toLowerCase()
    .replace(/[đĐ]/g, "d")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9\s]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function getDefaultMemoryPath(): string {
  const appData =
    process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
  return path.join(appData, "TianJi", "memory.json");
}

export function loadMemoryStore(filePath = getDefaultMemoryPath()): MemoryStoreData {
  try {
    if (!fs.existsSync(filePath)) {
      return {
        facts: [],
        routines: DEFAULT_ROUTINES.map((r) => ({ ...r, triggers: [...r.triggers], steps: [...r.steps] }))
      };
    }
    const raw = fs.readFileSync(filePath, "utf8");
    const parsed = JSON.parse(raw) as Partial<MemoryStoreData>;
    const facts = Array.isArray(parsed.facts)
      ? parsed.facts.filter(
          (f): f is MemoryFact =>
            Boolean(f) && typeof f.key === "string" && typeof f.value === "string"
        )
      : [];
    const routines =
      Array.isArray(parsed.routines) && parsed.routines.length > 0
        ? parsed.routines.filter(
            (r): r is RoutineDefinition =>
              Boolean(r) &&
              typeof r.id === "string" &&
              typeof r.name === "string" &&
              Array.isArray(r.triggers) &&
              Array.isArray(r.steps)
          )
        : DEFAULT_ROUTINES.map((r) => ({ ...r, triggers: [...r.triggers], steps: [...r.steps] }));
    return { facts, routines };
  } catch {
    return {
      facts: [],
      routines: DEFAULT_ROUTINES.map((r) => ({ ...r, triggers: [...r.triggers], steps: [...r.steps] }))
    };
  }
}

export function saveMemoryStore(
  data: MemoryStoreData,
  filePath = getDefaultMemoryPath()
): void {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, JSON.stringify(data, null, 2), "utf8");
}

export function upsertMemoryFact(
  key: string,
  value: string,
  category = "preference",
  filePath = getDefaultMemoryPath()
): MemoryFact {
  const cleanKey = key.trim();
  const cleanValue = value.trim();
  if (!cleanKey || !cleanValue) {
    throw new Error("Thiếu key hoặc value để ghi nhớ.");
  }
  const store = loadMemoryStore(filePath);
  const normKey = normalizeText(cleanKey);
  const now = new Date().toISOString();
  const fact: MemoryFact = {
    key: cleanKey,
    value: cleanValue,
    category: category.trim() || "preference",
    updatedAt: now
  };
  const existingIdx = store.facts.findIndex(
    (f) => normalizeText(f.key) === normKey
  );
  if (existingIdx >= 0) {
    store.facts[existingIdx] = fact;
  } else {
    store.facts.push(fact);
    if (store.facts.length > 120) {
      store.facts = store.facts.slice(-120);
    }
  }
  saveMemoryStore(store, filePath);
  return fact;
}

export function searchMemories(
  query = "",
  filePath = getDefaultMemoryPath()
): MemoryFact[] {
  const store = loadMemoryStore(filePath);
  const q = normalizeText(query);
  if (!q) return store.facts.slice(-25);
  return store.facts.filter((f) => {
    const haystack = normalizeText(`${f.key} ${f.value} ${f.category}`);
    return haystack.includes(q);
  });
}

export function upsertRoutine(
  routine: Omit<RoutineDefinition, "id"> & { id?: string },
  filePath = getDefaultMemoryPath()
): RoutineDefinition {
  const name = routine.name.trim();
  const triggers = routine.triggers.map((t) => t.trim()).filter(Boolean);
  if (!name || triggers.length === 0 || !Array.isArray(routine.steps) || routine.steps.length === 0) {
    throw new Error("Routine cần có tên, ít nhất 1 khẩu lệnh kích hoạt và 1 bước thực thi.");
  }
  const id =
    routine.id?.trim() ||
    normalizeText(name).replace(/\s+/g, "_") ||
    `routine_${Date.now()}`;
  const item: RoutineDefinition = {
    id,
    name,
    triggers,
    steps: routine.steps,
    replyZh: routine.replyZh?.trim() || "谨遵主命，已依例开启。",
    replyVi: routine.replyVi?.trim() || `Đã chạy thói quen "${name}".`
  };
  const store = loadMemoryStore(filePath);
  const idx = store.routines.findIndex((r) => r.id === id);
  if (idx >= 0) {
    store.routines[idx] = item;
  } else {
    store.routines.push(item);
  }
  saveMemoryStore(store, filePath);
  return item;
}

export function findMatchingRoutine(
  userText: string,
  routines?: RoutineDefinition[]
): RoutineDefinition | null {
  const norm = normalizeText(userText);
  if (!norm) return null;
  const list = routines ?? loadMemoryStore().routines;
  for (const r of list) {
    for (const trig of r.triggers) {
      const nt = normalizeText(trig);
      if (nt && (norm === nt || norm.includes(nt))) {
        return r;
      }
    }
  }
  return null;
}

export function formatMemoriesForPrompt(
  facts: MemoryFact[],
  routines: RoutineDefinition[]
): string {
  const lines: string[] = [];
  if (facts.length > 0) {
    lines.push("Ký ức dài hạn về chủ nhân:");
    for (const f of facts.slice(-20)) {
      lines.push(`- [${f.category}] ${f.key}: ${f.value}`);
    }
  }
  if (routines.length > 0) {
    lines.push(
      `Các thói quen/macro đã lưu: ${routines.map((r) => `${r.name} (id: ${r.id})`).join(", ")}.`
    );
  }
  return lines.join("\n");
}
