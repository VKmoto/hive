const crypto = require("crypto");

const host = "relay.aikeybot.ru";
const url = `wss://${host}/roy`;
const buckets = [1024, 4096, 16384, 65536, 262144];

function rawPublic(key, size) {
  const der = key.export({ format: "der", type: "spki" });
  return der.subarray(der.length - size);
}

function pad(payload) {
  const value = Buffer.isBuffer(payload) ? payload : Buffer.from(payload, "utf8");
  const needed = value.length + 4;
  const bucket = buckets.find((size) => size >= needed);
  if (!bucket) throw new Error("payload too large");
  const frame = crypto.randomBytes(bucket);
  frame.writeUInt32LE(value.length, 0);
  value.copy(frame, 4);
  return frame;
}

function unpad(frame) {
  const bytes = Buffer.from(frame);
  const length = bytes.readUInt32LE(0);
  if (!buckets.includes(bytes.length) || length <= 0 || length > bytes.length - 4) {
    throw new Error("bad padded frame");
  }
  return bytes.subarray(4, 4 + length);
}

const x = crypto.generateKeyPairSync("x25519");
const ed = crypto.generateKeyPairSync("ed25519");
const pq = crypto.generateKeyPairSync("ml-dsa-65");
const x25519Public = rawPublic(x.publicKey, 32);
const ed25519Public = rawPublic(ed.publicKey, 32);
const mldsaPublic = rawPublic(pq.publicKey, 1952);
const deviceId = x25519Public.toString("hex");
const topic = crypto.createHash("sha256")
  .update(Buffer.from("roy-relay-topic-v1\0"))
  .update(Buffer.from("public-probe-group"))
  .digest().subarray(0, 16).toString("base64url");
const nonce = crypto.randomBytes(16);
const ws = new WebSocket(url);
ws.binaryType = "arraybuffer";
let stage = "connecting";
const timeout = setTimeout(() => {
  console.error("FAIL timeout stage=" + stage);
  process.exit(1);
}, 15000);

function fail(message) {
  console.error("FAIL " + message + " stage=" + stage);
  try { ws.close(); } catch (_) {}
  clearTimeout(timeout);
  process.exit(1);
}

function sendCommand(command) {
  ws.send(new Uint8Array(pad(JSON.stringify(command))));
}

ws.addEventListener("open", () => {
  console.log("OPEN " + url);
  stage = "challenge";
});

ws.addEventListener("message", (event) => {
  let parsed;
  try {
    let text;
    if (typeof event.data === "string") {
      text = event.data;
    } else {
      const plain = unpad(event.data);
      text = plain.toString("utf8");
    }
    parsed = JSON.parse(text);
  } catch (e) {
    fail("invalid server frame: " + e.message);
    return;
  }
  if (stage === "challenge" && parsed.type === "challenge") {
    const serverNonce = Buffer.from(parsed.nonce, "base64");
    if (serverNonce.length !== 32) return fail("bad challenge nonce");
    const hostBytes = Buffer.from(host, "utf8");
    const length = Buffer.alloc(2);
    length.writeUInt16LE(hostBytes.length, 0);
    const material = Buffer.concat([
      Buffer.from("roy-relay-auth-v1\0"),
      length,
      hostBytes,
      serverNonce,
    ]);
    const edSig = crypto.sign(null, material, ed.privateKey);
    const pqSig = crypto.sign(null, material, pq.privateKey);
    if (edSig.length !== 64 || pqSig.length !== 3309) {
      return fail(`unexpected signature lengths ${edSig.length}/${pqSig.length}`);
    }
    ws.send(JSON.stringify({
      type: "auth",
      device_id: deviceId,
      x25519_public: x25519Public.toString("base64"),
      ed25519_public: ed25519Public.toString("base64"),
      mldsa_public: mldsaPublic.toString("base64"),
      proof: {
        ed25519_signature: edSig.toString("base64"),
        mldsa_signature: pqSig.toString("base64"),
      },
    }));
    stage = "auth_ok";
    console.log("AUTH_SENT");
    return;
  }
  if (stage === "auth_ok") {
    if (parsed.type !== "auth_ok") return fail("auth rejected: " + parsed.error);
    console.log("AUTH_OK");
    stage = "pong";
    sendCommand({ type: "ping", nonce: nonce.toString("base64") });
    return;
  }
  if (stage === "pong") {
    if (parsed.type !== "pong" || parsed.nonce !== nonce.toString("base64")) {
      return fail("bad pong");
    }
    console.log("PONG_OK");
    stage = "subscribed";
    sendCommand({ type: "subscribe", topic });
    return;
  }
  if (stage === "subscribed") {
    if (parsed.type !== "subscribed") return fail("subscribe error: " + parsed.error);
    console.log("SUBSCRIBED");
    stage = "published";
    sendCommand({
      type: "publish",
      topic,
      payload: Buffer.from("public-probe-opaque-payload").toString("base64"),
    });
    return;
  }
  if (stage === "published") {
    if (parsed.type !== "published") return fail("publish error: " + parsed.error);
    console.log("PUBLISHED_OK delivered=" + parsed.delivered);
    clearTimeout(timeout);
    stage = "done";
    ws.close(1000, "probe complete");
    setTimeout(() => process.exit(0), 100);
  }
});

ws.addEventListener("error", () => {
  if (stage !== "done") fail("websocket error");
});
ws.addEventListener("close", (event) => {
  if (stage !== "done") fail("closed early code=" + event.code);
});
