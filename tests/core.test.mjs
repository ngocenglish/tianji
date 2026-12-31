import test from "node:test";
import assert from "node:assert/strict";
import {
  buildWakeGreeting,
  DEFAULT_WAKE_PHRASES,
  matchWakePhrase,
  normalizeVietnamese,
  parseWakePhrases
} from "../dist/test-modules/shared/wakeMatcher.js";
import {
  hasCjkCharacters,
  splitZhAndVi
} from "../dist/test-modules/shared/replyParser.js";
import {
  prepareAudioForStt,
  sanitizeSttTranscript
} from "../dist/test-modules/shared/sttFilter.js";
import { shouldUseSkydiveVision } from "../dist/test-modules/shared/skydiveRouter.js";

test("wakeMatcher matches 'Tiểu Cơ', 'Tiểu Linh', legacy phrases, and phonetic variants", () => {
  assert.equal(normalizeVietnamese("  Thiên Cơ ơi!  "), "thien co oi");
  assert.equal(normalizeVietnamese("Tiểu Cơ!"), "tieu co");
  for (const sample of ["Tiểu Cơ", "tiểu cơ ơi", "tiêu cơ", "Tiểu Linh", "tiểu linh ơi", "xiaoji", "xiaoling"]) {
    assert.equal(matchWakePhrase(sample, DEFAULT_WAKE_PHRASES).matched, true, `Expected match for ${sample}`);
  }
  assert.equal(matchWakePhrase("Hôm nay thời tiết thế nào", DEFAULT_WAKE_PHRASES).matched, false);
  assert.deepEqual(parseWakePhrases("  Tiểu Cơ,  Tiểu Linh , tiểu cơ "), ["Tiểu Cơ", "Tiểu Linh"]);

  // Siri / Google One-Shot wake + command extraction
  const shot1 = matchWakePhrase("Tiểu Cơ, mở bài Có Mình Và Ta remix", DEFAULT_WAKE_PHRASES);
  assert.equal(shot1.matched, true);
  assert.equal(shot1.phrase, "Tiểu Cơ");
  assert.equal(shot1.remainder, "mở bài Có Mình Và Ta remix");

  const shot2 = matchWakePhrase("Tiểu Linh ơi đóng tab YouTube", DEFAULT_WAKE_PHRASES);
  assert.equal(shot2.matched, true);
  assert.equal(shot2.phrase, "Tiểu Linh");
  assert.equal(shot2.remainder, "đóng tab YouTube");

  const shot3 = matchWakePhrase("Tiểu Cơ ơi", DEFAULT_WAKE_PHRASES);
  assert.equal(shot3.matched, true);
  assert.equal(shot3.remainder, undefined);

  // TinyASR punctuated/capitalized one-shot commands
  const shot4 = matchWakePhrase("Tiểu Cơ, mở Chrome.", DEFAULT_WAKE_PHRASES);
  assert.equal(shot4.matched, true);
  assert.equal(shot4.remainder, "mở Chrome.");

  const shot5 = matchWakePhrase("Tiểu Linh ơi, chuyển bài tiếp theo!", DEFAULT_WAKE_PHRASES);
  assert.equal(shot5.matched, true);
  assert.equal(shot5.remainder, "chuyển bài tiếp theo!");
});

test("replyParser separates Chinese spoken text and Vietnamese subtitle cleanly", () => {
  assert.equal(hasCjkCharacters("天机系统已就绪"), true);
  assert.equal(hasCjkCharacters("Hệ thống đã sẵn sàng"), false);

  const parsed = splitZhAndVi("谨遵主命，已为主人打开。 ||VI|| Tuân lệnh chủ nhân, đã mở giúp người.");
  assert.equal(parsed.spokenZh, "谨遵主命，已为主人打开。");
  assert.equal(parsed.viSubtitle, "Tuân lệnh chủ nhân, đã mở giúp người.");

  const bare = splitZhAndVi("天机已遵命。 ||Thiên Cơ đã tuân lệnh.");
  assert.equal(bare.spokenZh, "天机已遵命。");
  assert.equal(bare.viSubtitle, "Thiên Cơ đã tuân lệnh.");
});

test("sttFilter rejects Whisper repetition loops and validates speech audio", () => {
  assert.equal(
    sanitizeSttTranscript(
      "Bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh",
      "command"
    ),
    ""
  );
  assert.equal(sanitizeSttTranscript("[âm nhạc]", "command"), "");
  assert.equal(
    sanitizeSttTranscript("Tiểu Cơ mở Chrome giúp tôi", "command"),
    "Tiểu Cơ mở Chrome giúp tôi"
  );
  assert.equal(prepareAudioForStt(new Float32Array(16000), 16000).valid, false);
  const speech = new Float32Array(9600).map((_, i) => 0.02 + Math.sin((2 * Math.PI * 300 * i) / 16000) * 0.25);
  assert.equal(prepareAudioForStt(speech, 16000).valid, true);
});

test("skydiveRouter routes visual/GUI commands cleanly", () => {
  assert.equal(shouldUseSkydiveVision("bấm vào nút Đăng nhập", false, "auto"), true);
  assert.equal(shouldUseSkydiveVision("trên màn hình đang mở gì", false, "auto"), true);
  assert.equal(shouldUseSkydiveVision("mở bài Lạc Trôi trên YouTube", false, "auto"), false);
  assert.equal(shouldUseSkydiveVision("bấm vào nút Đăng nhập", true, "off"), false);
});

test("replyParser handles CJK detection and empty/plain Vietnamese responses", () => {
  const plain = splitZhAndVi("Đã mở Chrome giúp chủ nhân.");
  assert.equal(plain.spokenZh, "Đã mở Chrome giúp chủ nhân.");
  assert.equal(plain.viSubtitle, undefined);

  const thinkStripped = splitZhAndVi("<think>reasoning</think>谨遵主命。 ||VI|| Tuân lệnh.");
  assert.equal(thinkStripped.spokenZh, "谨遵主命。");
  assert.equal(thinkStripped.viSubtitle, "Tuân lệnh.");
});

test("buildWakeGreeting only asks for commands on first wake, then replies 'Có tôi.'", () => {
  const firstVi = buildWakeGreeting(true, "guofeng_vi");
  assert.equal(firstVi.spoken, "Hệ thống Thiên Cơ đã sẵn sàng, xin chủ nhân phân phó.");

  const nextVi = buildWakeGreeting(false, "guofeng_vi");
  assert.equal(nextVi.spoken, "Có tôi.");
  assert.equal(nextVi.display, "Có tôi.");

  const firstZh = buildWakeGreeting(true, "guofeng_zh");
  assert.equal(firstZh.spoken, "天机系统已就绪，请主人吩咐。");
  assert.equal(firstZh.viSubtitle, "Hệ thống Thiên Cơ đã sẵn sàng, xin chủ nhân phân phó.");

  const nextZh = buildWakeGreeting(false, "guofeng_zh");
  assert.equal(nextZh.spoken, "我在。");
  assert.equal(nextZh.viSubtitle, "Có tôi.");

  const nextBilingual = buildWakeGreeting(false, "guofeng_bilingual");
  assert.equal(nextBilingual.spoken, "Có tôi.");
});
