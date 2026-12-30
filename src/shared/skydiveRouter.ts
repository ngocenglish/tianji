export type SkydiveMode = "auto" | "gemini_vision" | "local_vision" | "off";

export type SttModelPref = "fast_small" | "accurate_turbo" | "phowhisper" | "gemini_flash";

const VISUAL_GUI_REGEX =
  /(màn hình|bấm vào|nhấn vào|\bclick\b|chọn mục|điền vào|gõ vào|cuộn trang|cuộn xuống|cuộn lên|skydive|\bnút\b|soạn thư|gửi tin nhắn|trên trang|đang mở gì|đóng tab|chuyển tab|xem trang|đọc trang|nhìn màn|xem giúp|tìm nút|bấm nút|nhấn nút)/i;

export function shouldUseSkydiveVision(
  userText: string,
  includeScreen: boolean,
  skydiveMode: SkydiveMode
): boolean {
  if (skydiveMode === "off") return false;
  if (includeScreen) return true;
  return VISUAL_GUI_REGEX.test((userText ?? "").trim());
}
