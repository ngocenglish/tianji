import test from "node:test";
import assert from "node:assert/strict";
import { encodePowerShellCommand, runPowerShell } from "../dist/test-modules/main/powershell.js";
import {
  KillSwitchController,
  classifyCommand,
  normalizedToScreen
} from "../dist/test-modules/main/safetyCore.js";
import { TIANJI_TOOLS } from "../dist/test-modules/main/toolDefs.js";
import http from "node:http";
import { buildSystemPrompt } from "../dist/test-modules/main/promptBuilder.js";
import {
  normalizeOpenAIBaseUrl,
  parseOpenAIToolArguments,
  runOpenAIChatLoop,
  stripThinkingTags,
  toOpenAITools
} from "../dist/test-modules/main/openaiCore.js";
import {
  DEFAULT_LOCAL_MODEL,
  OLLAMA_API_ORIGIN,
  OLLAMA_OPENAI_BASE_URL
} from "../dist/test-modules/main/localOllama.js";
import {
  prepareAudioForStt,
  sanitizeSttTranscript
} from "../dist/test-modules/shared/sttFilter.js";
import { encodeFloat32ToWavBuffer } from "../dist/test-modules/main/localStt.js";
import {
  hasCjkCharacters,
  splitZhAndVi
} from "../dist/test-modules/shared/replyParser.js";
import edgeTts from "../dist/test-modules/main/edgeTts.cjs";
const {
  cleanTextForSpeech,
  isEdgeVoice,
  resolveEdgeVoiceForText,
  synthesizeEdgeSpeech
} = edgeTts;
import {
  DEFAULT_WAKE_PHRASES,
  matchWakePhrase,
  normalizeVietnamese,
  parseWakePhrases
} from "../dist/test-modules/shared/wakeMatcher.js";

test("encodePowerShellCommand + runPowerShell preserves Vietnamese UTF-8 output", async () => {
  const sample = "Thiên Cơ vận chuyển thành công";
  const encoded = encodePowerShellCommand(`Write-Output '${sample}'`);
  assert.ok(encoded.length > 20);
  const res = await runPowerShell(`Write-Output '${sample}'`, 8000);
  assert.equal(res.exitCode, 0);
  assert.equal(res.stdout.trim(), sample);
});

test("classifyCommand correctly classifies safe, confirm, and blocked commands", () => {
  assert.equal(classifyCommand("Get-Date"), "safe");
  assert.equal(classifyCommand("Get-Process"), "safe");
  assert.equal(classifyCommand("whoami"), "safe");
  assert.equal(classifyCommand("Get-ChildItem Desktop"), "safe");

  assert.equal(classifyCommand("Get-Process | Stop-Process -Name notepad"), "confirm");
  assert.equal(classifyCommand("New-Item -Path test.txt"), "confirm");
  assert.equal(classifyCommand("echo hello; Get-Date"), "confirm");

  assert.equal(classifyCommand("format C:"), "blocked");
  assert.equal(classifyCommand("Remove-Item -Recurse -Force C:\\"), "blocked");
  assert.equal(classifyCommand("reg delete HKLM\\Software\\Test"), "blocked");
  assert.equal(classifyCommand("cmdkey /list"), "blocked");
  assert.equal(classifyCommand("Get-Content C:\\Users\\me\\.ssh\\id_rsa"), "blocked");
  assert.equal(classifyCommand("   "), "blocked");
});

test("normalizedToScreen maps and clamps coordinates accurately", () => {
  const bounds = { x: 0, y: 0, width: 1920, height: 1080 };
  assert.deepEqual(normalizedToScreen(0, 0, bounds), { x: 0, y: 0 });
  assert.deepEqual(normalizedToScreen(500, 500, bounds), { x: 960, y: 540 });
  assert.deepEqual(normalizedToScreen(1000, 1000, bounds), { x: 1920, y: 1080 });
  assert.deepEqual(normalizedToScreen(-50, 1500, bounds), { x: 0, y: 1080 });

  const offsetBounds = { x: 100, y: 50, width: 1000, height: 500 };
  assert.deepEqual(normalizedToScreen(500, 500, offsetBounds), { x: 600, y: 300 });
});

test("TIANJI_TOOLS declares valid Gemini function tool schemas", () => {
  assert.ok(TIANJI_TOOLS.length >= 10);
  const names = new Set();
  for (const tool of TIANJI_TOOLS) {
    assert.equal(tool.type, "function");
    assert.ok(typeof tool.name === "string" && tool.name.length > 0);
    assert.ok(!names.has(tool.name), `Duplicate tool name: ${tool.name}`);
    names.add(tool.name);
    assert.ok(typeof tool.description === "string" && tool.description.length > 10);
    assert.equal(tool.parameters.type, "object");
    assert.equal(typeof tool.parameters.properties, "object");
  }
});

test("KillSwitchController transitions and detects mouse hijack", () => {
  const ks = new KillSwitchController();
  assert.equal(ks.isKilled(), false);
  assert.doesNotThrow(() => ks.assertActive());

  ks.recordProgrammaticCursor(500, 500, 1000);
  assert.equal(ks.checkUserMouseHijack({ x: 520, y: 510 }, 1500), false);
  assert.equal(ks.isKilled(), false);

  assert.equal(ks.checkUserMouseHijack({ x: 700, y: 500 }, 1500), true);
  assert.equal(ks.isKilled(), true);
  assert.throws(() => ks.assertActive());

  ks.resetKillSwitch();
  assert.equal(ks.isKilled(), false);
  assert.doesNotThrow(() => ks.assertActive());
});

test("wakeMatcher matches 'Tiểu Cơ', 'Tiểu Linh', legacy phrases, phonetic variants, and custom phrases", () => {
  assert.equal(normalizeVietnamese("  Thiên Cơ ơi!  "), "thien co oi");
  assert.equal(normalizeVietnamese("Tiểu Cơ!"), "tieu co");
  assert.equal(normalizeVietnamese("Bay đâu?"), "bay dau");

  const defaultPositives = [
    "Tiểu Cơ",
    "tiểu cơ ơi",
    "tiêu cơ",
    "tiểu cô",
    "tiểu ca",
    "tiểu ko",
    "xiaoji",
    "Tiểu Linh",
    "tiểu linh ơi",
    "tiểu lệnh",
    "tiều linh",
    "tieu lin",
    "xiaoling"
  ];
  for (const sample of defaultPositives) {
    const res = matchWakePhrase(sample, DEFAULT_WAKE_PHRASES);
    assert.equal(res.matched, true, `Expected wake match for: ${sample}`);
  }

  const legacyPositives = [
    "Bay đâu",
    "bay đâu!",
    "bây đâu",
    "bày đâu",
    "bai dau",
    "bay do",
    "Thiên Cơ",
    "thiên cơ ơi",
    "tiên cơ",
    "thiên cô",
    "Thiên Cơ nghe lệnh"
  ];
  for (const sample of legacyPositives) {
    const res = matchWakePhrase(sample, ["Bay đâu", "Thiên Cơ"]);
    assert.equal(res.matched, true, `Expected legacy wake match for: ${sample}`);
  }

  // Custom wake phrase with 1-char typo
  assert.equal(matchWakePhrase("linh nhi oi", ["Linh Nhi"]).matched, true);
  assert.equal(matchWakePhrase("linh nho oi", ["Linh Nhi"]).matched, true);

  // Unrelated Vietnamese sentences should not match
  const negatives = [
    "Hôm nay thời tiết thế nào",
    "Mở trình duyệt Chrome giúp tôi",
    "Kiểm tra lịch làm việc ngày mai",
    ""
  ];
  for (const sample of negatives) {
    const res = matchWakePhrase(sample, DEFAULT_WAKE_PHRASES);
    assert.equal(res.matched, false, `Did not expect wake match for: ${sample}`);
  }

  assert.deepEqual(parseWakePhrases("  Tiểu Cơ,  Tiểu Linh , tiểu cơ "), [
    "Tiểu Cơ",
    "Tiểu Linh"
  ]);
  assert.deepEqual(parseWakePhrases("   "), DEFAULT_WAKE_PHRASES);
});

test("buildSystemPrompt produces distinct ancient Chinese vocal style instructions", () => {
  const viPrompt = buildSystemPrompt({
    wakePhrases: ["Bay đâu", "Thiên Cơ"],
    readyGreeting: "Hệ thống Thiên Cơ đã sẵn sàng.",
    voiceStyle: "guofeng_vi"
  });
  assert.ok(viPrompt.includes("nữ khí linh"));
  assert.ok(viPrompt.includes("lồng tiếng nữ phim cổ trang / tiên hiệp Trung Quốc"));
  assert.ok(viPrompt.includes('"Bay đâu"'));
  assert.ok(viPrompt.includes('"Thiên Cơ"'));
  assert.ok(viPrompt.includes("Hệ thống Thiên Cơ đã sẵn sàng."));

  const biPrompt = buildSystemPrompt({
    wakePhrases: ["Bay đâu", "Thiên Cơ"],
    readyGreeting: "Hệ thống Thiên Cơ đã sẵn sàng.",
    voiceStyle: "guofeng_bilingual"
  });
  assert.ok(biPrompt.includes("天机在此"));
  assert.ok(biPrompt.includes("Song ngữ Trung–Việt"));

  const zhPrompt = buildSystemPrompt({
    wakePhrases: ["Bay đâu", "Thiên Cơ"],
    readyGreeting: "Hệ thống Thiên Cơ đã sẵn sàng.",
    voiceStyle: "guofeng_zh"
  });
  assert.ok(zhPrompt.includes("古风中文"));
  assert.ok(zhPrompt.includes("天机系统已就绪，请主人吩咐。"));
});

test("edgeTts cleans text, routes Xiaoxiao voice, and synthesizes real MP3 audio", async () => {
  assert.equal(isEdgeVoice("zh-CN-XiaoxiaoNeural"), true);
  assert.equal(isEdgeVoice("Vindemiatrix"), false);
  assert.equal(
    cleanTextForSpeech("**Chào chủ nhân** `open_url` https://example.com"),
    "Chào chủ nhân open url"
  );
  assert.equal(
    resolveEdgeVoiceForText("zh-CN-XiaoxiaoMultilingualNeural", "天机系统已就绪", "guofeng_zh"),
    "zh-CN-XiaoxiaoNeural"
  );
  assert.equal(
    resolveEdgeVoiceForText("zh-CN-XiaoxiaoNeural", "Hệ thống Thiên Cơ đã sẵn sàng.", "guofeng_vi"),
    "zh-CN-XiaoxiaoNeural"
  );

  const viRes = await synthesizeEdgeSpeech(
    "Hệ thống Thiên Cơ đã sẵn sàng.",
    "zh-CN-XiaoxiaoNeural",
    "guofeng_vi"
  );
  assert.equal(viRes.usedVoice, "zh-CN-XiaoxiaoNeural");
  assert.ok(Buffer.from(viRes.audioBase64, "base64").byteLength > 2000);

  const zhRes = await synthesizeEdgeSpeech(
    "天机系统已就绪，请主人吩咐。",
    "zh-CN-XiaoxiaoNeural",
    "guofeng_zh"
  );
  assert.equal(zhRes.usedVoice, "zh-CN-XiaoxiaoNeural");
  assert.ok(Buffer.from(zhRes.audioBase64, "base64").byteLength > 2000);
});

test("replyParser separates Chinese spoken text and Vietnamese subtitle cleanly", () => {
  assert.equal(hasCjkCharacters("天机系统已就绪"), true);
  assert.equal(hasCjkCharacters("Hệ thống đã sẵn sàng"), false);

  const parsed = splitZhAndVi("谨遵主命，已为主人打开。 ||VI|| Tuân lệnh chủ nhân, đã mở giúp người.");
  assert.equal(parsed.spokenZh, "谨遵主命，已为主人打开。");
  assert.equal(parsed.viSubtitle, "Tuân lệnh chủ nhân, đã mở giúp người.");

  const known = splitZhAndVi("天机系统已就绪，请主人吩咐。");
  assert.equal(known.spokenZh, "天机系统已就绪，请主人吩咐。");
  assert.ok(known.viSubtitle && known.viSubtitle.includes("Hệ thống Thiên Cơ đã sẵn sàng"));

  const plain = splitZhAndVi("Đã mở trình duyệt.");
  assert.equal(plain.spokenZh, "Đã mở trình duyệt.");
  assert.equal(plain.viSubtitle, undefined);
});

test("openaiCore normalizes URL, converts tools, runs multi-hop tool calls, and retries without tools on 400", async () => {
  assert.equal(normalizeOpenAIBaseUrl("  http://localhost:11434/v1/  "), "http://localhost:11434/v1");
  assert.equal(normalizeOpenAIBaseUrl("http://127.0.0.1:8000/v1/chat/completions"), "http://127.0.0.1:8000/v1");
  assert.equal(normalizeOpenAIBaseUrl("   "), "http://localhost:11434/v1");

  const mappedTools = toOpenAITools(TIANJI_TOOLS);
  assert.equal(mappedTools.length, TIANJI_TOOLS.length);
  assert.equal(mappedTools[0].type, "function");
  assert.equal(typeof mappedTools[0].function.name, "string");

  assert.deepEqual(parseOpenAIToolArguments('{"app_name":"chrome"}'), { app_name: "chrome" });
  assert.deepEqual(parseOpenAIToolArguments({ steps: 3 }), { steps: 3 });
  assert.deepEqual(parseOpenAIToolArguments("{bad json"), {});

  // Mock OpenAI-compatible HTTP server supporting 2-hop tool call + 400 retry-without-tools
  let callCount = 0;
  let forceRejectTools = false;
  const server = http.createServer((req, res) => {
    let raw = "";
    req.on("data", (c) => (raw += c));
    req.on("end", () => {
      const body = JSON.parse(raw);
      callCount += 1;
      res.setHeader("Content-Type", "application/json");

      if (forceRejectTools && body.tools) {
        res.statusCode = 400;
        res.end(JSON.stringify({ error: { message: "Model does not support tools" } }));
        return;
      }

      if (!forceRejectTools && callCount === 1) {
        assert.ok(Array.isArray(body.tools) && body.tools.length > 0);
        res.end(JSON.stringify({
          choices: [{
            message: {
              role: "assistant",
              content: null,
              tool_calls: [{
                id: "tc_1",
                type: "function",
                function: { name: "open_application", arguments: '{"app_name":"chrome"}' }
              }]
            }
          }]
        }));
        return;
      }

      res.end(JSON.stringify({
        choices: [{
          message: {
            role: "assistant",
            content: "谨遵主命，已为主人打开。 ||VI|| Tuân lệnh chủ nhân, đã mở giúp người."
          }
        }]
      }));
    });
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  const baseUrl = `http://127.0.0.1:${addr.port}/v1`;

  try {
    const executed = [];
    const res1 = await runOpenAIChatLoop({
      baseUrl,
      model: "custom-model",
      systemPrompt: "sys",
      history: [],
      userText: "Mở Chrome",
      tools: TIANJI_TOOLS,
      supportsTools: true,
      supportsVision: false,
      fallbackReply: "fallback",
      toolRunner: async (name, args) => {
        executed.push({ name, args });
        return { ok: true, data: { opened: "chrome" } };
      }
    });
    assert.equal(executed.length, 1);
    assert.equal(executed[0].name, "open_application");
    assert.equal(res1.reply, "谨遵主命，已为主人打开。");
    assert.equal(res1.viSubtitle, "Tuân lệnh chủ nhân, đã mở giúp người.");
    assert.deepEqual(res1.toolsExecuted, ["open_application"]);

    // Test retry-without-tools fallback on HTTP 400
    forceRejectTools = true;
    const res2 = await runOpenAIChatLoop({
      baseUrl,
      model: "no-tools-model",
      systemPrompt: "sys",
      history: [],
      userText: "Xin chào",
      tools: TIANJI_TOOLS,
      supportsTools: true,
      supportsVision: false,
      fallbackReply: "fallback",
      toolRunner: async () => ({ ok: true })
    });
    assert.equal(res2.reply, "谨遵主命，已为主人打开。");
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});

test("stripThinkingTags removes reasoning blocks and localOllama exports valid defaults", async () => {
  assert.equal(
    stripThinkingTags("<think>internal reasoning\nline 2</think>谨遵主命。 ||VI|| Tuân lệnh."),
    "谨遵主命。 ||VI|| Tuân lệnh."
  );
  assert.equal(
    stripThinkingTags("  <THINK>x</THINK>  OK  "),
    "OK"
  );
  assert.equal(stripThinkingTags("plain reply"), "plain reply");

  assert.equal(DEFAULT_LOCAL_MODEL, "qwen2.5:3b");
  assert.equal(OLLAMA_API_ORIGIN, "http://127.0.0.1:11434");
  assert.equal(OLLAMA_OPENAI_BASE_URL, "http://127.0.0.1:11434/v1");

  const server = http.createServer((req, res) => {
    res.setHeader("Content-Type", "application/json");
    res.end(
      JSON.stringify({
        choices: [
          {
            message: {
              role: "assistant",
              content: "<think>đang suy nghĩ</think>天机已就绪。 ||VI|| Thiên Cơ đã sẵn sàng."
            }
          }
        ]
      })
    );
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  const baseUrl = `http://127.0.0.1:${addr.port}/v1`;
  try {
    const res = await runOpenAIChatLoop({
      baseUrl,
      model: "qwen3:4b",
      systemPrompt: "sys",
      history: [],
      userText: "Xin chào",
      tools: [],
      supportsTools: false,
      supportsVision: false,
      fallbackReply: "fallback",
      toolRunner: async () => ({ ok: true })
    });
    assert.equal(res.reply, "天机已就绪。");
    assert.equal(res.viSubtitle, "Thiên Cơ đã sẵn sàng.");
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});

test("sttFilter rejects Whisper repetition loops/hallucinations and validates/normalizes speech audio", () => {
  // Exact screenshot repetition loop
  assert.equal(
    sanitizeSttTranscript(
      "Bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh bây giờ, anh đã đánh",
      "command"
    ),
    ""
  );

  // Known Whisper silence/YouTube hallucinations
  assert.equal(sanitizeSttTranscript("Cảm ơn các bạn đã xem video", "command"), "");
  assert.equal(sanitizeSttTranscript("[âm nhạc]", "command"), "");
  assert.equal(sanitizeSttTranscript("Hãy subscribe cho kênh Ghiền Mì Gõ", "command"), "");

  // Valid Vietnamese commands preserved
  assert.equal(
    sanitizeSttTranscript("Tiểu Cơ mở Chrome giúp tôi", "command"),
    "Tiểu Cơ mở Chrome giúp tôi"
  );
  assert.equal(
    sanitizeSttTranscript("Tăng âm lượng lên một chút", "command"),
    "Tăng âm lượng lên một chút"
  );

  // Silence / tiny noise rejected
  const silence = new Float32Array(16000);
  assert.equal(prepareAudioForStt(silence, 16000).valid, false);
  const tinyNoise = new Float32Array(16000).map((_, i) => Math.sin(i * 0.1) * 0.005);
  assert.equal(prepareAudioForStt(tinyNoise, 16000).valid, false);

  // Synthetic 0.6s speech-level sine burst accepted & normalized near 0.78 peak
  const speech = new Float32Array(9600).map((_, i) => 0.02 + Math.sin((2 * Math.PI * 300 * i) / 16000) * 0.25);
  const prepared = prepareAudioForStt(speech, 16000);
  assert.equal(prepared.valid, true);
  assert.ok(prepared.peak >= 0.74 && prepared.peak <= 0.82, `Unexpected normalized peak: ${prepared.peak}`);
});

test("encodeFloat32ToWavBuffer emits valid 16kHz mono PCM16 WAV header and clamped samples", () => {
  const samples = new Float32Array([-1.5, -0.5, 0, 0.5, 1.5]);
  const wav = encodeFloat32ToWavBuffer(samples, 16000);
  assert.equal(wav.byteLength, 44 + samples.length * 2);
  assert.equal(wav.toString("ascii", 0, 4), "RIFF");
  assert.equal(wav.readUInt32LE(4), 36 + samples.length * 2);
  assert.equal(wav.toString("ascii", 8, 12), "WAVE");
  assert.equal(wav.readUInt16LE(20), 1); // PCM
  assert.equal(wav.readUInt16LE(22), 1); // mono
  assert.equal(wav.readUInt32LE(24), 16000); // sampleRate
  assert.equal(wav.readUInt16LE(34), 16); // bitsPerSample
  assert.equal(wav.readInt16LE(44), -32768); // clamped -1.5
  assert.equal(wav.readInt16LE(48), 0);
  assert.equal(wav.readInt16LE(52), 32767); // clamped 1.5
});
