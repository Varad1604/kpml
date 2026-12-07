import { createServer, request } from 'node:http';
import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';
import { extname, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const frontend = fileURLToPath(new URL('./frontend/dist', import.meta.url));
const frontendPort = Number(process.argv[2] || 5180);
const backendPort = Number(process.argv[3] || 3014);
const contentTypes = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.woff2': 'font/woff2',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
};

function isForwardedHttps(req) {
  return req.socket.remoteAddress === '127.0.0.1' && req.headers['x-forwarded-proto'] === 'https';
}

function proxy(req, res) {
  const headers = {
    ...req.headers,
    'x-forwarded-for': req.socket.remoteAddress,
    'x-original-path': new URL(req.url, 'http://localhost').pathname,
  };
  delete headers.connection;
  delete headers.forwarded;
  // The tunnel agent connects over IPv4 loopback and terminates HTTPS.
  // Only local proxies can signal HTTPS to the API.
  if (isForwardedHttps(req)) {
    headers.forwarded = 'proto=https';
  }
  const upstream = request({
    host: '127.0.0.1',
    port: backendPort,
    method: req.method,
    path: req.url,
    headers,
  }, (reply) => {
    // Same-origin PDF previews use an iframe in the document checklist.
    res.writeHead(reply.statusCode ?? 502, { ...reply.headers, 'x-frame-options': 'DENY' });
    reply.pipe(res);
  });
  upstream.on('error', () => {
    if (res.headersSent) return res.destroy();
    res.writeHead(502, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ error: { code: 'NETWORK_UNAVAILABLE', message: 'The integration API is not reachable.' } }));
  });
  req.on('aborted', () => upstream.destroy());
  req.pipe(upstream);
}

const server = createServer(async (req, res) => {
  res.setHeader('X-Content-Type-Options', 'nosniff');
  res.setHeader('Referrer-Policy', 'same-origin');
  if (isForwardedHttps(req)) {
    res.setHeader('Strict-Transport-Security', 'max-age=31536000; includeSubDomains');
  }
  try {
    const pathname = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
    if (pathname.startsWith('/api/')) return proxy(req, res);
    if (req.method !== 'GET' && req.method !== 'HEAD') {
      res.writeHead(405, { Allow: 'GET, HEAD' }).end();
      return;
    }
    const file = resolve(frontend, '.' + (pathname === '/' ? '/index.html' : pathname));
    if (!file.startsWith(frontend + sep)) {
      res.writeHead(404).end();
      return;
    }
    const fileStat = await stat(file);
    if (!fileStat.isFile()) {
      res.writeHead(404).end();
      return;
    }
    if (extname(file) === '.html') {
      res.setHeader('X-Frame-Options', 'DENY');
      res.setHeader(
        'Content-Security-Policy',
        "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; " +
        "frame-src 'self' blob:; frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'self'",
      );
    }
    res.writeHead(200, {
      'Content-Type': contentTypes[extname(file)] ?? 'application/octet-stream',
      'Content-Length': fileStat.size,
      'Cache-Control': pathname.startsWith('/assets/') ? 'public, max-age=31536000, immutable' : 'no-store',
    });
    if (req.method === 'HEAD') return res.end();
    createReadStream(file).on('error', () => res.destroy()).pipe(res);
  } catch {
    if (res.headersSent) return res.destroy();
    res.writeHead(404).end();
  }
});
server.on('error', (error) => { console.error(error.message); process.exitCode = 1; });
// 0.0.0.0 so the same copy of the app also answers on the plant's Wi-Fi. The API stays on
// loopback; this server proxies /api to it, and the session cookie follows the request's
// own Host (localhost keeps today's __Host- cookie, a LAN address gets the plain one).
server.listen(frontendPort, '0.0.0.0', () => console.log(`KPMPL is available at http://localhost:${frontendPort}/#/home (and on this PC's network address)`));
