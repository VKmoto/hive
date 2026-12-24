const crypto = require("crypto");

const host = "relay.aikeybot.ru";
const url = `wss://${host}/roy`;
const buckets = [1024, 4096, 16384, 65536, 262144];

function rawPublic(key, size) {
  const der = key.export({ format: "der", type: "spki" });
  return der.subarray(der.length - size);
}

function pad(payload) {
  const value = Buffer.from(payload, "utf8");
  const bucket = buckets.find((size) => size >= value.length + 4);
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
  return bytes.subarray(4, 4 + length).toString("utf8");
}

class ProbeClient {
  constructor(label) {
    this.label = label;
    this.queue = [];
    this.waiters = [];
  }

  async connect() {
    this.ws = new WebSocket(url);
    this.ws.binaryType = "arraybuffer";
    this.ws.addEventListener("message", (event) => {
      try {
        const text = typeof event.data === "string" ? event.data : unpad(event.data);
        const message = JSON.parse(text);
        const waiter = this.waiters.find((entry) => entry.predicate(message));
        if (waiter) {
          this.waiters.splice(this.waiters.indexOf(waiter), 1);
          waiter.resolve(message);
        } else {
          this.queue.push(message);
        }
      } catch (error) {
        console.error("BAD_FRAME " + this.label + " " + error.message);
        process.exit(1);
      }
    });
    await new Promise((resolve, reject) => {
      this.ws.addEventListener("open", resolve, { once: true });
      this.ws.addEventListener("error", () => reject(new Error(this.label + " websocket error")), { once: true });
    });
  }

  next(predicate, timeoutMs = 5000) {
    const index = this.queue.findIndex(predicate);
    if (index >= 0) return Promise.resolve(this.queue.splice(index, 1)[0]);
    return new Promise((resolve, reject) => {
      const entry = { predicate, resolve };
      this.waiters.push(entry);
      setTimeout(() => {
        const at = this.waiters.indexOf(entry);
        if (at >= 0) {
          this.waiters.splice(at, 1);
          reject(new Error(this.label + " response timeout"));
        }
      }, timeoutMs);
    });
  }

  sendCommand(command) {
    this.ws.send(new Uint8Array(pad(JSON.stringify(command))));
  }

  close() {
    try { this.ws.close(1000, "probe complete"); } catch (_) {}
  }
}

async function authenticate(client) {
  const x = crypto.generateKeyPairSync("x25519");
  const ed = crypto.generateKeyPairSync("ed25519");
  const pq = crypto.generateKeyPairSync("ml-dsa-65");
  const x25519Public = rawPublic(x.publicKey, 32);
  const ed25519Public = rawPublic(ed.publicKey, 32);
  const mldsaPublic = rawPublic(pq.publicKey, 1952);
  const challenge = await client.next((message) => message.type === "challenge");
  const serverNonce = Buffer.from(challenge.nonce, "base64");
  const hostBytes = Buffer.from(host, "utf8");
  const length = Buffer.alloc(2);
  length.writeUInt16LE(hostBytes.length, 0);
  const material = Buffer.concat([
    Buffer.from("roy-relay-auth-v1\0"), length, hostBytes, serverNonce,
  ]);
  client.ws.send(JSON.stringify({
    type: "auth",
    device_id: x25519Public.toString("hex"),
    x25519_public: x25519Public.toString("base64"),
    ed25519_public: ed25519Public.toString("base64"),
    mldsa_public: mldsaPublic.toString("base64"),
    proof: {
      ed25519_signature: crypto.sign(null, material, ed.privateKey).toString("base64"),
      mldsa_signature: crypto.sign(null, material, pq.privateKey).toString("base64"),
    },
  }));
  const ok = await client.next((message) => message.type === "auth_ok" || message.type === "error");
  if (ok.type !== "auth_ok") throw new Error(client.label + " auth rejected: " + ok.error);
  console.log("AUTH_OK " + client.label);
}

(async () => {
  const timeout = setTimeout(() => {
    console.error("FAIL overall timeout");
    process.exit(1);
  }, 20000);
  const subscriber = new ProbeClient("subscriber");
  const publisher = new ProbeClient("publisher");
  await Promise.all([subscriber.connect(), publisher.connect()]);
  await Promise.all([authenticate(subscriber), authenticate(publisher)]);
  const topic = crypto.createHash("sha256")
    .update(Buffer.from("roy-relay-topic-v1\0"))
    .update(Buffer.from("public-two-client-probe"))
    .digest().subarray(0, 16).toString("base64url");
  subscriber.sendCommand({ type: "subscribe", topic });
  const subscribed = await subscriber.next((message) => message.type === "subscribed");
  if (subscribed.topic !== topic) throw new Error("subscribed topic mismatch");
  console.log("SUBSCRIBED");
  const payload = Buffer.from("two-client-" + crypto.randomBytes(12).toString("hex")).toString("base64");
  publisher.sendCommand({ type: "publish", topic, payload });
  const ack = await publisher.next((message) => message.type === "published");
  if (ack.delivered < 1) throw new Error("delivered=" + ack.delivered);
  console.log("PUBLISHED_OK delivered=" + ack.delivered);
  const message = await subscriber.next((entry) => entry.type === "message");
  if (message.topic !== topic || message.payload !== payload) throw new Error("forwarded payload mismatch");
  console.log("RECEIVED_OK bytes=" + Buffer.from(message.payload, "base64").length);
  clearTimeout(timeout);
  subscriber.close();
  publisher.close();
  setTimeout(() => process.exit(0), 150);
})().catch((error) => {
  console.error("FAIL " + error.message);
  process.exit(1);
});
