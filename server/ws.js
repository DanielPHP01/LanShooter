// Минимальный WebSocket-сервер (RFC 6455) без внешних пакетов: текстовые кадры, ping/pong, закрытие.
import crypto from 'crypto';
import { EventEmitter } from 'events';

const GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

export class WsConn extends EventEmitter {
  constructor(socket, req) {
    super();
    this.socket = socket;
    this.ip = (req.socket.remoteAddress || '').replace('::ffff:', '');
    this.buf = Buffer.alloc(0);
    this.frag = [];
    this.open = true;
    socket.setNoDelay(true);
    socket.on('data', (d) => this.onData(d));
    socket.on('close', () => this.closed());
    socket.on('error', () => this.closed());
  }
  closed() {
    if (!this.open) return;
    this.open = false;
    this.emit('close');
  }
  onData(d) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, d]) : d;
    for (;;) {
      const b = this.buf;
      if (b.length < 2) return;
      const fin = b[0] & 0x80, op = b[0] & 0x0f, masked = b[1] & 0x80;
      let len = b[1] & 0x7f, off = 2;
      if (len === 126) { if (b.length < 4) return; len = b.readUInt16BE(2); off = 4; }
      else if (len === 127) { if (b.length < 10) return; len = Number(b.readBigUInt64BE(2)); off = 10; }
      if (len > 1 << 20) { this.socket.destroy(); return; }
      const mOff = off; if (masked) off += 4;
      if (b.length < off + len) return;
      let payload = b.subarray(off, off + len);
      if (masked) {
        const m = b.subarray(mOff, mOff + 4);
        payload = Buffer.from(payload);
        for (let i = 0; i < payload.length; i++) payload[i] ^= m[i & 3];
      }
      this.buf = b.subarray(off + len);
      if (op === 8) { this.sendFrame(8, Buffer.alloc(0)); this.socket.end(); this.closed(); return; }
      if (op === 9) { this.sendFrame(10, payload); continue; }
      if (op === 10) continue;
      if (op === 0 || op === 1 || op === 2) {
        this.frag.push(payload);
        if (fin) {
          const all = this.frag.length === 1 ? this.frag[0] : Buffer.concat(this.frag);
          this.frag = [];
          let msg;
          try { msg = JSON.parse(all.toString('utf8')); } catch { continue; }
          this.emit('message', msg);
        }
      }
    }
  }
  sendFrame(op, data) {
    if (!this.open) return;
    const len = data.length;
    let head;
    if (len < 126) { head = Buffer.from([0x80 | op, len]); }
    else if (len < 65536) { head = Buffer.alloc(4); head[0] = 0x80 | op; head[1] = 126; head.writeUInt16BE(len, 2); }
    else { head = Buffer.alloc(10); head[0] = 0x80 | op; head[1] = 127; head.writeBigUInt64BE(BigInt(len), 2); }
    try { this.socket.write(Buffer.concat([head, data])); } catch { this.closed(); }
  }
  send(obj) { this.sendFrame(1, Buffer.from(typeof obj === 'string' ? obj : JSON.stringify(obj))); }
  close() { this.sendFrame(8, Buffer.alloc(0)); this.socket.end(); this.closed(); }
}

export function attachWs(server, onConn) {
  server.on('upgrade', (req, socket) => {
    const key = req.headers['sec-websocket-key'];
    if (!key || (req.headers.upgrade || '').toLowerCase() !== 'websocket') { socket.destroy(); return; }
    const accept = crypto.createHash('sha1').update(key + GUID).digest('base64');
    socket.write('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n' +
      `Sec-WebSocket-Accept: ${accept}\r\n\r\n`);
    onConn(new WsConn(socket, req));
  });
}
