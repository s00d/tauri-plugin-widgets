#!/usr/bin/env node
// The Wear OS e2e fixture server (scripts/sh/wear-e2e.sh): `source` responses and url images
// for the emulators, which reach the host as 10.0.2.2. Every request is logged as one line,
// headers included, so the script can assert which secret headers a device sent.
//
//   node scripts/sh/wear-http.mjs <port> <log file>
//
//   GET /json/<name>        {"name":<name>,"n":<requests for name>}
//   GET /img/<rrggbb>.png   a 32x32 PNG of that colour
import { createServer } from "node:http";
import { appendFileSync } from "node:fs";
import { deflateSync, crc32 } from "node:zlib";

const [port, logFile] = [Number(process.argv[2] ?? 8765), process.argv[3]];
if (!logFile) throw new Error("usage: wear-http.mjs <port> <log file>");

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

function png(hex, size = 32) {
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr.set([8, 2, 0, 0, 0], 8); // 8-bit RGB
  const row = Buffer.alloc(1 + size * 3);
  for (let x = 0; x < size; x++) row.set([r, g, b], 1 + x * 3);
  const raw = Buffer.concat(Array.from({ length: size }, () => row));
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const counts = new Map();
createServer((req, res) => {
  appendFileSync(logFile, `${new Date().toISOString()} ${req.method} ${req.url} ${JSON.stringify(req.headers)}\n`);
  const json = req.url.match(/^\/json\/([\w.-]+)$/);
  const img = req.url.match(/^\/img\/([0-9a-fA-F]{6})\.png$/);
  if (json) {
    const n = (counts.get(json[1]) ?? 0) + 1;
    counts.set(json[1], n);
    res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ name: json[1], n }));
  } else if (img) {
    res.writeHead(200, { "content-type": "image/png" }).end(png(img[1]));
  } else {
    res.writeHead(404).end();
  }
}).listen(port, "127.0.0.1", () => appendFileSync(logFile, `listening ${port}\n`));
