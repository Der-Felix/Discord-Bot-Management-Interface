"use strict";
// Verschlüsselt eine selbst ausgewählte Datei für genau eine Aufgabe des Servers (src/web/upload.rs).
// Liefert nur das JSON-Objekt, verschickt nichts und merkt sich nichts. Klappt das Verschlüsseln
// nicht, gibt es einen Fehler mit einem Text zum Anzeigen, nie den Inhalt im Klartext.
async function encryptUpload(file, challenge) {
  const subtle = globalThis.crypto?.subtle;
  if (!globalThis.isSecureContext || !subtle)
    throw new Error("Hochladen geht nur verschlüsselt. Öffne das Dashboard über HTTPS oder direkt auf dem Gerät, auf dem es läuft.");
  const outdated = "Der Server und diese Seite passen nicht zusammen. Lade die Seite neu und versuch es noch einmal.";
  const tooBig = "Die Datei ist zu groß, erlaubt sind 512 KiB.";
  const MAX = 512 * 1024;

  // In Stücken, weil ein Aufruf nicht beliebig viele Werte verträgt.
  const encode = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
    return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const decode = (text, length) => {
    if (typeof text !== "string" || !/^[\w-]+$/.test(text)) throw new Error(outdated);
    const bytes = Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (letter) => letter.charCodeAt(0));
    if (bytes.length !== length) throw new Error(outdated);
    return bytes;
  };

  if (challenge?.version !== 1) throw new Error(outdated);
  if (!(file instanceof Blob)) throw new Error("Wähl zuerst eine Datei aus.");
  if (file.size > MAX) throw new Error(tooBig);
  let content;
  try {
    content = await file.arrayBuffer();
  } catch {
    throw new Error("Die Datei ließ sich nicht lesen. Wähl sie noch einmal aus.");
  }
  if (content.byteLength > MAX) throw new Error(tooBig);

  try {
    const id = decode(challenge.id, 32);
    const serverBytes = decode(challenge.key, 65);
    const curve = { name: "ECDH", namedCurve: "P-256" };
    const server = await subtle.importKey("raw", serverBytes, curve, false, []);
    // Gilt nur für diese Datei und lässt sich nicht auslesen.
    const own = await subtle.generateKey(curve, false, ["deriveBits"]);
    const ownBytes = new Uint8Array(await subtle.exportKey("raw", own.publicKey));

    // Bindet Schlüssel und Inhalt an diese Aufgabe und an beide Seiten.
    const bound = new Uint8Array(await new Blob(["discord-bmi upload v1", id, serverBytes, ownBytes]).arrayBuffer());
    const shared = await subtle.deriveBits({ name: "ECDH", public: server }, own.privateKey, 256);
    const base = await subtle.importKey("raw", shared, "HKDF", false, ["deriveKey"]);
    const key = await subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: id, info: bound }, base, { name: "AES-GCM", length: 256 }, false, ["encrypt"]);

    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = await subtle.encrypt({ name: "AES-GCM", iv, additionalData: bound, tagLength: 128 }, key, content);
    return { version: 1, id: challenge.id, key: encode(ownBytes), iv: encode(iv), data: encode(new Uint8Array(data)) };
  } catch (error) {
    if (error.message === outdated) throw error;
    throw new Error("Die Datei ließ sich nicht verschlüsseln. Lade die Seite neu und versuch es noch einmal.");
  }
}
