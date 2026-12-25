// Записки между браузерами, которые ещё не знакомы. Идут через публичные серверы сообщений (MQTT 3.1.1), сразу через два:
// если один не работает, хватит второго. Читать эти серверы может кто угодно, поэтому записки зашифрованы ключом из пароля
// игры, а место, где они лежат, — отпечаток того же ключа. Сама игра здесь не ходит, только знакомство.
const SERVERS = ['wss://broker.hivemq.com:8884/mqtt', 'wss://broker.emqx.io:8084/mqtt'];
const enc = new TextEncoder(), dec = new TextDecoder();
export const randomId = (n = 12) => Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => b.toString(16).padStart(2, '0')).join('');
export const through = async (data, stream) => new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(stream)).arrayBuffer());

// ---------- MQTT: вход, подписка, отправка без подтверждений ----------
const join = (...parts) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
};
const text = (s) => { const b = enc.encode(s); return join([b.length >> 8, b.length & 255], b); };
function packet(head, ...parts) {
  const body = join(...parts), size = [];
  let n = body.length;
  do { size.push((n & 127) | (n > 127 ? 128 : 0)); n >>= 7; } while (n);
  return join([head], size, body);
}
// Первый целый пакет из накопленных байтов: [тип, тело, сколько байтов занял]. Сервер вправе резать их как угодно.
function parse(b) {
  let n = 0, at = 1;
  for (let k = 0; ; k += 7) {
    if (at >= b.length) return null;
    const c = b[at++];
    n |= (c & 127) << k;
    if (c < 128) break;
    if (k > 14) throw new Error('непонятный пакет');
  }
  return b.length < at + n ? null : [b[0] >> 4, b.subarray(at, at + n), at + n];
}
function server(url, topic, onNote, onState) {
  let ws, timer, buf = new Uint8Array(0), wait = 1000, heard = 0, closed = false;
  const me = { ready: false };
  const got = ([type, body]) => {
    if (type === 2) { if (body[1]) ws.close(); else ws.send(packet(0x82, [0, 1], text(topic), [0])); }
    if (type === 9) { me.ready = true; wait = 1000; onState(); }
    if (type === 3) onNote(body.slice(2 + body[0] * 256 + body[1]));
  };
  const open = () => {
    const w = ws = new WebSocket(url, 'mqtt');
    w.binaryType = 'arraybuffer';
    buf = new Uint8Array(0);
    w.onopen = () => w.send(packet(0x10, text('MQTT'), [4, 2, 0, 120], text(randomId(10))));
    w.onmessage = ({ data }) => {
      heard = Date.now();
      buf = join(buf, new Uint8Array(data));
      try { for (let p; (p = parse(buf)); buf = buf.slice(p[2])) got(p); } catch { w.close(); }
    };
    w.onclose = () => {
      me.ready = false;
      if (closed) return;
      onState();
      timer = setTimeout(open, wait);
      wait = Math.min(wait * 2, 30000);
    };
  };
  // без этого сервер через пару минут тишины отключит хозяина, который ждёт друзей
  const beat = setInterval(() => {
    if (!me.ready) return;
    if (Date.now() - heard > 150000) ws.close(); else ws.send(Uint8Array.of(0xc0, 0));
  }, 30000);
  me.send = (to, data) => { if (me.ready) ws.send(packet(0x30, text(to), data)); };
  me.close = () => { closed = true; clearInterval(beat); clearTimeout(timer); ws.close(); };
  open();
  return me;
}

// Пароль короткий, чтобы его можно было продиктовать. Поэтому ключ из него считается намеренно долго (доли секунды):
// перебирать все пароли по запискам с публичного сервера выйдет слишком дорого.
const ROUNDS = 600000;
async function stretch(pass) {
  const from = await crypto.subtle.importKey('raw', enc.encode(pass), 'PBKDF2', false, ['deriveBits']);
  return crypto.subtle.deriveBits({ name: 'PBKDF2', hash: 'SHA-256', salt: enc.encode('Особняк 5×5'), iterations: ROUNDS }, from, 256);
}

/** Почтовый ящик name в комнате с паролем pass. Записки приходят в on(записка), возможно дважды: серверов два. */
export async function mailbox(pass, name, on, onState = () => {}) {
  const secret = new Uint8Array(await stretch(pass));
  const hash = async (s) => new Uint8Array(await crypto.subtle.digest('SHA-256', join(enc.encode(s), secret)));
  const place = Array.from((await hash('место')).subarray(0, 16), (b) => b.toString(16).padStart(2, '0')).join('');
  const key = await crypto.subtle.importKey('raw', await hash('ключ'), 'AES-GCM', false, ['encrypt', 'decrypt']);
  const topic = (to) => `${place}/${to}`;
  // адрес ящика входит в подпись: записку нельзя переложить в чужой
  const how = (to, iv) => ({ name: 'AES-GCM', iv, additionalData: enc.encode(topic(to)) });
  const read = async (b) => {
    if (b.length > 16384) return;
    let note;
    try {
      const plain = await crypto.subtle.decrypt(how(name, b.subarray(0, 12)), key, b.subarray(12));
      note = JSON.parse(dec.decode(await through(plain, new DecompressionStream('deflate-raw'))));
    } catch { return; } // чужое или испорченное
    on(note);
  };
  const all = SERVERS.map((url) => server(url, topic(name), read, () => onState(all.some((s) => s.ready))));
  return {
    async send(to, note) {
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const plain = await through(enc.encode(JSON.stringify(note)), new CompressionStream('deflate-raw'));
      const data = join(iv, new Uint8Array(await crypto.subtle.encrypt(how(to, iv), key, plain)));
      all.forEach((s) => s.send(topic(to), data));
    },
    ready: () => all.some((s) => s.ready),
    close: () => all.forEach((s) => s.close()),
  };
}
