const crypto = require("crypto");

function rawPublic(key, size) {
  const der = key.export({ format: "der", type: "spki" });
  return der.subarray(der.length - size);
}

(async () => {
  const x = crypto.generateKeyPairSync("x25519");
  const ed = crypto.generateKeyPairSync("ed25519");
  const pq = crypto.generateKeyPairSync("ml-dsa-65");
  const x25519Public = rawPublic(x.publicKey, 32);
  const ed25519Public = rawPublic(ed.publicKey, 32);
  const mldsaPublic = rawPublic(pq.publicKey, 1952);
  const deviceId = x25519Public.toString("hex");
  const timestamp = BigInt(Math.floor(Date.now() / 1000));
  const nonce = crypto.randomBytes(16);
  const log = "public upload probe: ok\n";
  const timestampBytes = Buffer.alloc(8);
  timestampBytes.writeBigUInt64LE(timestamp, 0);
  const digest = crypto.createHash("sha256").update(log, "utf8").digest();
  const material = Buffer.concat([
    Buffer.from("roy-diagnostics-upload-v1\0"),
    timestampBytes,
    digest,
    Buffer.from(deviceId, "ascii"),
    nonce,
  ]);
  const edSig = crypto.sign(null, material, ed.privateKey);
  const pqSig = crypto.sign(null, material, pq.privateKey);
  const body = JSON.stringify({
    version: 1,
    device_id: deviceId,
    x25519_public: x25519Public.toString("base64"),
    ed25519_public: ed25519Public.toString("base64"),
    mldsa_public: mldsaPublic.toString("base64"),
    timestamp: Number(timestamp),
    nonce: nonce.toString("base64"),
    log,
    proof: {
      ed25519_signature: edSig.toString("base64"),
      mldsa_signature: pqSig.toString("base64"),
    },
  });
  const response = await fetch("https://relay.aikeybot.ru/api/diagnostics", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body,
  });
  const text = await response.text();
  console.log("UPLOAD_HTTP_" + response.status + " " + text);
  const json = JSON.parse(text);
  if (response.status !== 200 || json.ok !== true || !json.id) process.exit(1);
})().catch((error) => {
  console.error("FAIL " + error.message);
  process.exit(1);
});
