// Внешний подписчик на topic реального Android-устройства. Он не знает
// ключей группы и не расшифровывает payload: цель — доказать, что relay
// пересылает настоящее зашифрованное сообщение с Infinix.
const crypto = require("crypto");

const host = "relay.aikeybot.ru";
const url = `wss://${host}/roy`;
const groupId = process.argv[2];
const reflect = process.argv.includes("--reflect");
const chunkMode = process.argv.includes("--chunks");
const chunkParts = new Map();
const chunkFrames = new Map();
let expectedChunks = 0;
let reflectedAcks = 0;
if (!groupId) {
  console.error("usage: node device_topic_subscriber.js <groupId>");
  process.exit(2);
}
const topic = crypto.createHash("sha256")
  .update(Buffer.from("roy-relay-topic-v1\0"))
  .update(Buffer.from(groupId, "utf8"))
  .digest().subarray(0, 16).toString("base64url");
const buckets = [1024, 4096, 16384, 65536, 262144];

function rawPublic(key, size) {
  const der = key.export({ format: "der", type: "spki" });
  return der.subarray(der.length - size);
}

function pad(value) {
  const input = Buffer.from(value, "utf8");
  const bucket = buckets.find((size) => size >= input.length + 4);
  if (!bucket) throw new Error("payload too large");
  const frame = crypto.randomBytes(bucket);
  frame.writeUInt32LE(input.length, 0);
  input.copy(frame, 4);
  return frame;
}

function unpad(frame) {
  const bytes = Buffer.from(frame);
  const length = bytes.readUInt32LE(0);
  if (!buckets.includes(bytes.length) || length <= 0 || length > bytes.length - 4) {
    throw new Error("bad padded frame");
  }
  return bytes.subarray(4, 4 + length).toString("utf8");
}

(async () => {
  const x = crypto.generateKeyPairSync("x25519");
  const ed = crypto.generateKeyPairSync("ed25519");
  const pq = crypto.generateKeyPairSync("ml-dsa-65");
  const xPublic = rawPublic(x.publicKey, 32);
  const edPublic = rawPublic(ed.publicKey, 32);
  const mlPublic = rawPublic(pq.publicKey, 1952);
  const ws = new WebSocket(url);
  ws.binaryType = "arraybuffer";
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", () => reject(new Error("websocket error")), { once: true });
  });
  const timeout = setTimeout(() => {
    console.error("FAIL timeout");
    process.exit(1);
  }, 60000);
  let stage = "challenge";
  ws.addEventListener("message", (event) => {
    const decoded = JSON.parse(
      typeof event.data === "string" ? event.data : unpad(event.data),
    );
    if (stage === "challenge" && decoded.type === "challenge") {
      const hostBytes = Buffer.from(host, "utf8");
      const hostLength = Buffer.alloc(2);
      hostLength.writeUInt16LE(hostBytes.length, 0);
      const material = Buffer.concat([
        Buffer.from("roy-relay-auth-v1\0"),
        hostLength,
        hostBytes,
        Buffer.from(decoded.nonce, "base64"),
      ]);
      ws.send(JSON.stringify({
        type: "auth",
        device_id: xPublic.toString("hex"),
        x25519_public: xPublic.toString("base64"),
        ed25519_public: edPublic.toString("base64"),
        mldsa_public: mlPublic.toString("base64"),
        proof: {
          ed25519_signature: crypto.sign(null, material, ed.privateKey).toString("base64"),
          mldsa_signature: crypto.sign(null, material, pq.privateKey).toString("base64"),
        },
      }));
      stage = "auth";
      return;
    }
    if (stage === "auth" && decoded.type === "auth_ok") {
      ws.send(new Uint8Array(pad(JSON.stringify({ type: "subscribe", topic }))));
      stage = "subscribed";
      return;
    }
    if (stage === "subscribed" && decoded.type === "subscribed") {
      console.log("SUBSCRIBED group=" + groupId + " topic=" + topic);
      stage = "message";
      return;
    }
    if (stage === "message" && decoded.type === "message") {
      if (decoded.topic !== topic) return;
      const payload = Buffer.from(decoded.payload, "base64");
      if (chunkMode) {
        if (payload.length < 52 || payload.subarray(0, 8).toString("latin1") !== "ROYCHNK1") {
          console.error("EXPECTED_CHUNK got bytes=" + payload.length);
          process.exit(1);
        }
        const index = payload.readInt32BE(40);
        expectedChunks = payload.readInt32BE(44);
        const totalBytes = payload.readInt32BE(48);
        const digest = payload.subarray(8, 40);
        chunkParts.set(index, payload.subarray(52));
        chunkFrames.set(index, payload);
        console.log("CHUNK_RECEIVED index=" + index + " count=" + expectedChunks +
          " bytes=" + (payload.length - 52));
        if (chunkParts.size === expectedChunks) {
          const assembled = Buffer.concat(
            Array.from({ length: expectedChunks }, (_, i) => chunkParts.get(i)),
          );
          const ok = assembled.length === totalBytes &&
            crypto.createHash("sha256").update(assembled).digest().equals(digest);
          console.log("CHUNKS_ASSEMBLED total=" + assembled.length +
            " sha256=" + (ok ? "OK" : "MISMATCH"));
          if (!ok) process.exit(1);
          stage = "reflecting";
          for (const part of chunkFrames.values()) {
            ws.send(new Uint8Array(pad(JSON.stringify({
              type: "publish",
              topic,
              payload: part.toString("base64"),
            }))));
          }
        }
        return;
      }
      console.log("MESSAGE_RECEIVED topic=" + topic + " bytes=" + payload.length);
      if (!reflect) {
        console.log("PAYLOAD_B64=" + decoded.payload);
      }
      if (reflect) {
        ws.send(new Uint8Array(pad(JSON.stringify({
          type: "publish",
          topic,
          payload: decoded.payload,
        }))));
        stage = "reflect_published";
        return;
      }
      clearTimeout(timeout);
      stage = "done";
      ws.close(1000, "received");
      setTimeout(() => process.exit(0), 120);
      return;
    }
    if (stage === "reflect_published" && decoded.type === "published") {
      console.log("REFLECT_PUBLISHED delivered=" + decoded.delivered);
      clearTimeout(timeout);
      stage = "done";
      ws.close(1000, "reflected");
      setTimeout(() => process.exit(0), 120);
      return;
    }
    if (stage === "reflecting" && decoded.type === "published") {
      reflectedAcks += 1;
      if (reflectedAcks === expectedChunks) {
        console.log("REFLECTED_CHUNKS=" + reflectedAcks +
          " delivered=" + decoded.delivered);
        clearTimeout(timeout);
        stage = "done";
        ws.close(1000, "reflected chunks");
        setTimeout(() => process.exit(0), 120);
      }
      return;
    }
    if (decoded.type === "error") {
      console.error("FAIL relay " + decoded.error);
      process.exit(1);
    }
  });
})().catch((error) => {
  console.error("FAIL " + error.message);
  process.exit(1);
});
