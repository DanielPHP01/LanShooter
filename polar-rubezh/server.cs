// Polar Rubezh - LAN team shooter server. Single file, C# 5, no dependencies.
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Msg = System.Collections.Generic.Dictionary<string, object>;

struct V3 {
  public double x, y, z;
  public V3(double a, double b, double c) { x = a; y = b; z = c; }
  public static V3 operator +(V3 a, V3 b) { return new V3(a.x + b.x, a.y + b.y, a.z + b.z); }
  public static V3 operator -(V3 a, V3 b) { return new V3(a.x - b.x, a.y - b.y, a.z - b.z); }
  public static V3 operator *(V3 a, double k) { return new V3(a.x * k, a.y * k, a.z * k); }
  public double Len { get { return Math.Sqrt(x * x + y * y + z * z); } }
  public double[] Arr { get { return new[] { Math.Round(x, 3), Math.Round(y, 3), Math.Round(z, 3) }; } }
}

// The map is a grid of 2 m tiles, each with a height. Client and server share it.
static class World {
  public const int W = 48, H = 36; public const double T = 2, Wall = 6;
  public static double[,] h = new double[W, H];
  public static int[][] Zones = { new[] { 33, 3, 39, 8 }, new[] { 31, 27, 38, 32 } };
  static int[] spawnA = { 2, 14, 6, 21 }, spawnD = { 41, 14, 45, 21 };
  static Dictionary<int, int[]> flows = new Dictionary<int, int[]>();

  static void Rect(int x0, int z0, int x1, int z1, double v) { for (int x = x0; x <= x1; x++) for (int z = z0; z <= z1; z++) h[x, z] = v; }
  static World() {
    Rect(0, 0, W - 1, H - 1, Wall);
    int[][] open = {
      new[]{2,13,8,22}, new[]{39,13,45,22}, new[]{30,2,42,10}, new[]{28,25,41,33},
      new[]{4,4,7,13}, new[]{4,3,18,6}, new[]{18,2,24,9}, new[]{24,4,30,7},
      new[]{4,22,7,31}, new[]{4,28,16,31}, new[]{16,25,22,33}, new[]{22,28,28,31},
      new[]{8,16,18,19}, new[]{17,13,29,22}, new[]{29,16,39,19},
      new[]{26,8,28,13}, new[]{28,8,30,9}, new[]{20,9,22,13}, new[]{24,22,26,28},
      new[]{40,10,42,13}, new[]{39,22,41,25}, new[]{33,10,35,16}, new[]{32,19,34,25} };
    foreach (var r in open) Rect(r[0], r[1], r[2], r[3], 0);
    // low platforms, crates (jumpable) and tall containers
    Rect(34, 4, 38, 7, .4); Rect(32, 28, 34, 31, .4);
    int[][] tall = { new[]{36,5,37,5}, new[]{31,2,31,3}, new[]{22,16,23,17}, new[]{19,21,20,22}, new[]{27,14,27,15}, new[]{35,29,35,30}, new[]{29,33,31,33},
      new[]{11,3,11,4}, new[]{21,4,21,5}, new[]{11,30,11,31}, new[]{19,28,19,29}, new[]{14,16,14,17}, new[]{32,16,32,17}, new[]{41,31,41,33}, new[]{42,2,42,3} };
    foreach (var r in tall) Rect(r[0], r[1], r[2], r[3], 2.6);
    int[][] low = { new[]{34,8,34,8}, new[]{39,5,39,6}, new[]{32,6,32,6}, new[]{37,27,37,27}, new[]{30,27,30,28}, new[]{38,31,38,32}, new[]{24,18,24,18}, new[]{18,14,18,15}, new[]{28,20,28,21},
      new[]{15,6,15,6}, new[]{7,9,7,9}, new[]{23,8,23,8}, new[]{26,4,26,4}, new[]{4,26,4,26}, new[]{14,28,14,28}, new[]{17,32,18,32}, new[]{24,31,24,31}, new[]{36,19,36,19}, new[]{10,19,10,19}, new[]{26,25,26,25}, new[]{35,12,35,12}, new[]{32,22,32,22}, new[]{28,11,28,11} };
    foreach (var r in low) Rect(r[0], r[1], r[2], r[3], 1.1);
  }
  public static double At(int x, int z) { return x < 0 || z < 0 || x >= W || z >= H ? 99 : h[x, z]; }
  public static double AtPos(double x, double z) { return At((int)Math.Floor(x / T), (int)Math.Floor(z / T)); }
  public static bool Walk(int x, int z) { return At(x, z) < .5; }
  public static V3 Center(int tile) { int x = tile % W, z = tile / W; return new V3((x + .5) * T, At(x, z), (z + .5) * T); }
  public static int Tile(V3 p) { return Math.Max(0, Math.Min(H - 1, (int)(p.z / T))) * W + Math.Max(0, Math.Min(W - 1, (int)(p.x / T))); }
  public static int ZoneAt(V3 p) {
    int x = (int)(p.x / T), z = (int)(p.z / T);
    for (int i = 0; i < 2; i++) { var r = Zones[i]; if (x >= r[0] && x <= r[2] && z >= r[1] && z <= r[3]) return i; }
    return -1;
  }
  public static int RandomTile(int[] r, Random rnd) {
    for (int i = 0; i < 200; i++) { int x = rnd.Next(r[0], r[2] + 1), z = rnd.Next(r[1], r[3] + 1); if (Walk(x, z)) return z * W + x; }
    return r[1] * W + r[0];
  }
  public static int[] Spawn(bool attack) { return attack ? spawnA : spawnD; }

  public static double Ray(V3 o, V3 d, double max) {
    int ix = (int)Math.Floor(o.x / T), iz = (int)Math.Floor(o.z / T), sx = d.x > 0 ? 1 : -1, sz = d.z > 0 ? 1 : -1;
    double inf = double.PositiveInfinity, t = 0;
    double mx = Math.Abs(d.x) < 1e-9 ? inf : ((ix + (d.x > 0 ? 1 : 0)) * T - o.x) / d.x, mz = Math.Abs(d.z) < 1e-9 ? inf : ((iz + (d.z > 0 ? 1 : 0)) * T - o.z) / d.z;
    double dx = Math.Abs(d.x) < 1e-9 ? inf : T / Math.Abs(d.x), dz = Math.Abs(d.z) < 1e-9 ? inf : T / Math.Abs(d.z);
    while (t < max) {
      double hh = At(ix, iz), tn = Math.Min(Math.Min(mx, mz), max);
      if (o.y + d.y * t < hh - 1e-6) return t;
      if (o.y + d.y * tn < hh) return (hh - o.y) / d.y;
      if (tn >= max) return max;
      if (mx < mz) { ix += sx; t = mx; mx += dx; } else { iz += sz; t = mz; mz += dz; }
    }
    return max;
  }
  // Distance-to-goal field for bots, cached per goal tile.
  public static int[] Flow(int goal) {
    int[] f; if (flows.TryGetValue(goal, out f)) return f;
    f = new int[W * H]; for (int i = 0; i < f.Length; i++) f[i] = 99999;
    var q = new Queue<int>(); f[goal] = 0; q.Enqueue(goal);
    while (q.Count > 0) {
      int c = q.Dequeue(), x = c % W, z = c / W;
      for (int k = 0; k < 4; k++) {
        int a = x + (k == 0 ? 1 : k == 1 ? -1 : 0), b = z + (k == 2 ? 1 : k == 3 ? -1 : 0);
        if (Walk(a, b) && f[b * W + a] == 99999) { f[b * W + a] = f[c] + 1; q.Enqueue(b * W + a); }
      }
    }
    flows[goal] = f; return f;
  }
}

class Weapon {
  public string name; public int price, mag, reserve, pellets, reward; public double dmg, interval, spread, kick, reload, speed, range; public bool auto, zoom;
  public Weapon(string n, int p, double d, double i, int m, int r, double s, double k, double rl, double sp, double rg, bool a, int pel, bool z, int rw) {
    name = n; price = p; dmg = d; interval = i; mag = m; reserve = r; spread = s; kick = k; reload = rl; speed = sp; range = rg; auto = a; pellets = pel; zoom = z; reward = rw;
  }
  public static Weapon[] All = {
    new Weapon("Ледоруб",   0,  50, .55,  0,   0, 0,    0,    0,   5.6, 1.9, true,  1, false, 900),
    new Weapon("Искра",     0,  27, .15, 14,  56, .009, .014, 1.5, 5.4, .80, false, 1, false, 300),
    new Weapon("Оса",    1300,  23, .078,32, 128, .018, .009, 2.0, 5.3, .78, true,  1, false, 500),
    new Weapon("Кувалда",1500,  14, .85,  7,  28, .055, .05,  2.6, 5.1, .55, false, 9, false, 700),
    new Weapon("Буран",  2900,  34, .105,30,  90, .008, .016, 2.4, 4.9, .95, true,  1, false, 300),
    new Weapon("Игла",   4300, 115, 1.4,  5,  25, .002, .06,  3.0, 4.6, .99, false, 1, true,  150) };
}

class Snap { public double t; public V3 p; public bool c; }

class Player {
  public int id, team = -1, w = 1, hp = 100, armor, primary, frag, smoke, k, d, money, sq, dmgRound;
  public string name; public bool bot, alive, crouch, kit, use; public V3 pos; public double yaw, pitch, useT, lastShot, respawn;
  public List<Snap> hist = new List<Snap>(); public Client cl;
  // bot brain
  public Player target; public int goal, site, ammo = 30, burst; public double scan, react, nextShot, reload, strafe, strafeT, hold, alertT, alertYaw, jx, jz, lookT, lookYaw;
  public double Height { get { return crouch ? 1.25 : 1.8; } }
  public V3 Eye { get { return new V3(pos.x, pos.y + Height - .18, pos.z); } }
  public void ClearGear() { primary = 0; armor = 0; kit = false; frag = smoke = 0; w = 1; }
}
class Nade { public int id, kind; public V3 p, v; public double t; public Player owner; }
class Cloud { public V3 p; public double until; }

class Client {
  public TcpClient tcp; public NetworkStream s; public bool local; public Player pl; public volatile bool dead;
  BlockingCollection<byte[]> q = new BlockingCollection<byte[]>();
  public void Start() { var t = new Thread(Writer); t.IsBackground = true; t.Start(); }
  void Writer() {
    try { foreach (var b in q.GetConsumingEnumerable()) s.Write(b, 0, b.Length); } catch { }
    Close();
  }
  public void Send(string text, bool droppable) {
    if (dead || droppable && q.Count > 20) return;
    if (q.Count > 2000) { Close(); return; }
    Raw(1, Encoding.UTF8.GetBytes(text));
  }
  public void Raw(int op, byte[] d) {
    var m = new MemoryStream(); m.WriteByte((byte)(128 | op));
    if (d.Length < 126) m.WriteByte((byte)d.Length);
    else if (d.Length < 65536) { m.WriteByte(126); m.WriteByte((byte)(d.Length >> 8)); m.WriteByte((byte)d.Length); }
    else { m.WriteByte(127); for (int i = 7; i >= 0; i--) m.WriteByte((byte)((long)d.Length >> (8 * i))); }
    m.Write(d, 0, d.Length);
    try { q.Add(m.ToArray()); } catch { }
  }
  public void Close() { dead = true; try { q.CompleteAdding(); } catch { } try { tcp.Close(); } catch { } }
}

class Game {
  const double FreezeT = 7, RoundT = 110, FuseT = 38, BuyT = 15; const int WinAt = 8, HalfAt = 7;
  public object L = new object(); public List<Client> clients = new List<Client>(); public string[] urls = new string[0];
  List<Player> ps = new List<Player>(); List<Nade> nades = new List<Nade>(); List<Cloud> clouds = new List<Cloud>();
  Random R = new Random(); JavaScriptSerializer js = new JavaScriptSerializer(); Stopwatch sw = Stopwatch.StartNew();
  double now, until, liveAt; string phase = "idle"; int nextId = 1, atk, round, planSite, size = 4, diff = 1; int[] sc = new int[2]; bool dirty;
  int bomb = 3, bombSite; Player carrier; V3 bombPos; double boomAt;
  static string[] Names = { "Песец", "Морж", "Вьюга", "Торос", "Сивуч", "Иней", "Кайра", "Нерпа", "Буёк", "Пурга", "Сугроб", "Чайка" };

  double Rnd(double a, double b) { return a + R.NextDouble() * (b - a); }
  static Msg M(params object[] kv) { var m = new Msg(); for (int i = 0; i < kv.Length; i += 2) m[(string)kv[i]] = kv[i + 1]; return m; }
  void All(Msg m) { var s = js.Serialize(m); foreach (var c in clients) c.Send(s, false); }
  void To(Player p, Msg m) { if (p != null && p.cl != null) p.cl.Send(js.Serialize(m), false); }
  void Say(string text) { All(M("t", "msg", "m", text)); }
  bool Attacks(Player p) { return p.team == atk; }
  bool Live { get { return phase == "live" || phase == "planted" || phase == "warm" || phase == "end"; } }
  IEnumerable<Player> Alive(int team) { return ps.Where(p => p.alive && p.team == team); }
  Client Admin() { return clients.FirstOrDefault(c => c.local && !c.dead) ?? clients.FirstOrDefault(c => !c.dead); }

  // ---------------------------------------------------------------- clients
  public void Join(Client c) {
    lock (L) {
      clients.Add(c); var p = new Player { id = nextId++, name = "Игрок", cl = c }; c.pl = p; ps.Add(p);
      var hs = new double[World.W * World.H]; for (int i = 0; i < hs.Length; i++) hs[i] = World.h[i % World.W, i / World.W];
      To(p, M("t", "init", "id", p.id, "w", World.W, "h", World.H, "hs", hs, "zones", World.Zones, "urls", urls, "winAt", WinAt,
        "wp", Weapon.All.Select(w => M("n", w.name, "p", w.price, "mag", w.mag, "res", w.reserve, "i", w.interval, "sp", w.spread, "k", w.kick, "rl", w.reload, "v", w.speed, "auto", w.auto, "pel", w.pellets, "zoom", w.zoom)).ToArray()));
      dirty = true;
    }
  }
  public void Leave(Client c) {
    lock (L) {
      if (!clients.Remove(c)) return;
      if (c.pl.alive) Kill(c.pl, null, -1, false);
      ps.Remove(c.pl); if (c.pl.team >= 0) Say(c.pl.name + " вышел"); Fill(); dirty = true;
    }
  }
  static double D(object o) { double d = Convert.ToDouble(o, CultureInfo.InvariantCulture); return double.IsNaN(d) || double.IsInfinity(d) ? 0 : d; }
  static V3 Vec(object o) { var a = (System.Collections.ArrayList)o; return new V3(D(a[0]), D(a[1]), D(a[2])); }
  static string Clean(object o, int max) { var s = new string(((o as string) ?? "").Where(ch => !char.IsControl(ch)).ToArray()).Trim(); return s.Length > max ? s.Substring(0, max) : s; }

  public void OnMessage(Client c, string text) {
    lock (L) {
      now = sw.Elapsed.TotalSeconds; var m = js.Deserialize<Msg>(text); var p = c.pl;
      switch ((string)m["t"]) {
        case "s":
          if (!p.alive || (int)D(m["sq"]) != p.sq) break;
          var np = Vec(m["p"]);
          if (World.AtPos(np.x, np.z) < np.y + .7 && np.y < 20 && np.y > -1) p.pos = np;
          p.yaw = D(m["y"]); p.pitch = D(m["x"]); p.crouch = D(m["c"]) > 0;
          int w = (int)D(m["w"]); if (w >= 0 && w <= 7) p.w = w;
          p.use = D(m["u"]) > 0; break;
        case "f": var dirs = ((System.Collections.ArrayList)m["d"]).Cast<object>().Take(9).Select(Vec).ToArray(); Fire(p, (int)D(m["w"]), Vec(m["o"]), dirs, D(m["rt"])); break;
        case "g": Throw(p, (int)D(m["k"]), Vec(m["o"]), Vec(m["d"])); break;
        case "r": All(M("t", "rl", "id", p.id)); break;
        case "buy": Buy(p, Clean(m["i"], 10)); break;
        case "chat": var txt = Clean(m["m"], 120); if (txt != "") All(M("t", "chat", "n", p.name, "tm", p.team, "m", txt)); break;
        case "ping": c.Send(js.Serialize(M("t", "pong", "c", m["c"])), true); break;
        case "join":
          var n = Clean(m["n"], 16); if (n != "") p.name = n;
          int team = (int)D(m["tm"]); if (team == 2) team = ps.Count(q => q.team == 0 && !q.bot && q != p) <= ps.Count(q => q.team == 1 && !q.bot && q != p) ? 0 : 1;
          SetTeam(p, team == 0 || team == 1 ? team : -1); break;
        case "cfg":
          if (Admin() != c) break;
          if (m.ContainsKey("size")) size = Math.Max(0, Math.Min(8, (int)D(m["size"])));
          if (m.ContainsKey("diff")) diff = Math.Max(0, Math.Min(2, (int)D(m["diff"])));
          Fill(); if (m.ContainsKey("restart") && phase != "idle" && phase != "warm") StartMatch(); break;
      }
      dirty = dirty || (string)m["t"] != "s" && (string)m["t"] != "ping" && (string)m["t"] != "f";
    }
  }
  void SetTeam(Player p, int team) {
    if (p.team == team) return;
    if (p.alive) Kill(p, null, -1, false);
    p.team = team; p.money = 900; p.k = p.d = 0; p.ClearGear();
    if (team >= 0) Say(p.name + (team == 0 ? " теперь за «Янтарь»" : " теперь за «Бирюзу»"));
    Fill();
    if (team >= 0 && !p.alive && (phase == "freeze" || phase == "warm")) Spawn(p);
  }
  // Keeps each side at the configured size with bots and picks the right mode.
  void Fill() {
    int humans = ps.Count(p => !p.bot && p.team >= 0);
    for (int t = 0; t < 2; t++) {
      int want = humans == 0 ? 0 : Math.Max(0, size - ps.Count(p => !p.bot && p.team == t));
      while (ps.Count(p => p.bot && p.team == t) > want) {
        var b = ps.Where(p => p.bot && p.team == t).OrderBy(p => p.alive).First(); if (b.alive) Kill(b, null, -1, false); ps.Remove(b);
      }
      while (ps.Count(p => p.bot && p.team == t) < want) {
        var name = Names.Where(x => !ps.Any(p => p.name == x)).OrderBy(x => R.Next()).FirstOrDefault() ?? "Бот";
        var b = new Player { id = nextId++, name = name, bot = true, team = t, money = 900 }; ps.Add(b);
        if (phase == "freeze" || phase == "warm") { Spawn(b); BotBuy(b); }
      }
    }
    bool both = ps.Any(p => p.team == 0) && ps.Any(p => p.team == 1);
    if (humans == 0) { phase = "idle"; nades.Clear(); clouds.Clear(); bomb = 3; }
    else if (!both) { if (phase != "warm") { phase = "warm"; bomb = 3; carrier = null; foreach (var p in ps) if (p.team >= 0 && !p.alive) Spawn(p); } }
    else if (phase == "idle" || phase == "warm") StartMatch();
    dirty = true;
  }

  // ---------------------------------------------------------------- rounds
  void StartMatch() { sc[0] = sc[1] = 0; round = 0; atk = 0; foreach (var p in ps) { p.k = p.d = 0; p.money = 900; p.ClearGear(); p.alive = false; } NewRound(); }
  void NewRound() {
    round++;
    if (round == HalfAt + 1) { atk = 1 - atk; foreach (var p in ps) { p.money = 900; p.ClearGear(); } Say("Смена сторон"); }
    nades.Clear(); clouds.Clear(); phase = "freeze"; until = now + FreezeT; planSite = R.Next(2);
    int i = 0; foreach (var p in ps) if (p.team >= 0) { p.site = i++ % 2; Spawn(p); if (p.bot) BotBuy(p); }
    var a = ps.Where(Attacks).ToList(); carrier = a.Count > 0 ? a[R.Next(a.Count)] : null; bomb = carrier == null ? 3 : 0;
    All(M("t", "round", "n", round, "atk", atk)); dirty = true;
  }
  void Spawn(Player p) {
    V3 c; int tries = 0; do c = World.Center(World.RandomTile(World.Spawn(Attacks(p)), R)); while (tries++ < 60 && ps.Any(q => q != p && q.alive && (q.pos - c).Len < 1.9));
    p.pos = new V3(c.x + Rnd(-.3, .3), c.y, c.z + Rnd(-.3, .3)); p.yaw = Attacks(p) ? Math.PI / 2 : -Math.PI / 2; p.pitch = 0;
    p.hp = 100; p.alive = true; p.crouch = p.use = false; p.useT = 0; p.hist.Clear(); p.sq++; p.w = p.primary > 0 ? p.primary : 1; if (phase == "warm") p.money = 12000;
    p.target = null; p.hold = 0; p.goal = -1; p.burst = 0; p.reload = 0; p.alertT = 0; p.ammo = Weapon.All[p.w].mag; p.jx = Rnd(-.45, .45); p.jz = Rnd(-.45, .45);
    To(p, M("t", "spawn", "p", p.pos.Arr, "y", p.yaw, "sq", p.sq));
  }
  void End(int team, string why) {
    if (phase == "end" || phase == "over") return;
    sc[team]++; foreach (var p in ps) if (p.team >= 0) p.money = Math.Min(12000, p.money + (p.team == team ? 3000 : 1900));
    bool over = sc[team] >= WinAt; phase = over ? "over" : "end"; until = now + (over ? 10 : 5);
    var mvp = ps.Where(p => p.team == team).OrderByDescending(p => p.dmgRound).FirstOrDefault(); foreach (var p in ps) p.dmgRound = p == mvp ? p.dmgRound : 0;
    All(M("t", "end", "w", team, "why", why, "over", over, "mvp", mvp == null || mvp.dmgRound == 0 ? "" : mvp.name)); if (mvp != null) mvp.dmgRound = 0; dirty = true;
  }
  void Buy(Player p, string item) {
    if (!p.alive || !(phase == "freeze" || phase == "warm" || phase == "live" && now - liveAt < BuyT)) { To(p, M("t", "msg", "m", "Закупка закрыта")); return; }
    int price; Action give;
    if (item == "armor") { if (p.armor >= 100) return; price = 700; give = () => p.armor = 100; }
    else if (item == "kit") { if (p.kit || Attacks(p)) return; price = 400; give = () => p.kit = true; }
    else if (item == "frag") { if (p.frag >= 2) return; price = 300; give = () => p.frag++; }
    else if (item == "smoke") { if (p.smoke >= 1) return; price = 300; give = () => p.smoke++; }
    else { int w; if (!int.TryParse(item, out w) || w < 2 || w > 5 || p.primary == w) return; price = Weapon.All[w].price; give = () => { p.primary = w; p.w = w; p.ammo = Weapon.All[w].mag; }; }
    if (p.money < price) { To(p, M("t", "msg", "m", "Не хватает денег")); return; }
    p.money -= price; give(); dirty = true; To(p, M("t", "bought", "i", item));
  }
  void BotBuy(Player b) {
    if (b.primary == 0) {
      if (b.money >= 5200 && R.Next(4) == 0) Buy(b, "5"); else if (b.money >= 2900) Buy(b, "4"); else if (b.money >= 1900) Buy(b, R.Next(3) == 0 ? "3" : "2");
    }
    if (b.money >= 700) Buy(b, "armor"); if (!Attacks(b) && b.money >= 1500) Buy(b, "kit");
  }

  // ---------------------------------------------------------------- combat
  void Fire(Player p, int w, V3 o, V3[] dirs, double rt) {
    if (!p.alive || !Live || w < 0 || w > 5 || w > 1 && w != p.primary || dirs.Length == 0) return;
    var wp = Weapon.All[w]; if (now - p.lastShot < wp.interval * .6) return; p.lastShot = now;
    if ((o - p.Eye).Len > 2) o = p.Eye;
    rt = Math.Max(now - .5, Math.Min(now, rt)); double max = w == 0 ? wp.range : 150;
    var ends = new List<double[]>(); var hits = new Dictionary<Player, double>(); var heads = new HashSet<Player>();
    foreach (var d0 in dirs.Take(wp.pellets)) {
      if (d0.Len < .01) continue; var d = d0 * (1 / d0.Len); double best = World.Ray(o, d, max); Player hit = null; double mult = 1;
      foreach (var q in ps) {
        if (!q.alive || q.team == p.team || q == p) continue;
        V3 pos = q.pos; bool cr = q.crouch;
        for (int i = q.hist.Count - 1; i > 0; i--) if (q.hist[i - 1].t <= rt) { var a = q.hist[i - 1]; var b = q.hist[i]; double f = Math.Max(0, Math.Min(1, (rt - a.t) / Math.Max(1e-4, b.t - a.t))); pos = a.p + (b.p - a.p) * f; cr = a.c; break; }
        double tall = cr ? 1.25 : 1.8, t; 
        var hc = new V3(pos.x, pos.y + tall - .16, pos.z) - o; double tc = hc.x * d.x + hc.y * d.y + hc.z * d.z, dd = hc.Len * hc.Len - tc * tc;
        if (tc > 0 && dd < .21 * .21 && (t = tc - Math.Sqrt(.0441 - dd)) < best) { best = t; hit = q; mult = w == 0 ? 1 : 3.6; continue; }
        double ax = o.x - pos.x, az = o.z - pos.z, A = d.x * d.x + d.z * d.z, B = ax * d.x + az * d.z, C = ax * ax + az * az - .36 * .36, disc = B * B - A * C;
        if (A < 1e-9 || disc < 0) continue; t = (-B - Math.Sqrt(disc)) / A; double y = o.y + d.y * t - pos.y;
        if (t > 0 && t < best && y > 0 && y < tall - .3) { best = t; hit = q; mult = y < tall * .42 ? .75 : 1; }
      }
      ends.Add((o + d * best).Arr);
      if (hit != null) {
        double dmg = wp.dmg * mult * (w == 0 ? 1 : Math.Pow(wp.range, best / 25)), old; hits.TryGetValue(hit, out old); hits[hit] = old + dmg; if (mult > 3) heads.Add(hit);
      }
    }
    All(M("t", "shot", "id", p.id, "w", w, "o", o.Arr, "e", ends, "h", hits.Count > 0));
    foreach (var h in hits) Hurt(h.Key, p, h.Value, w, heads.Contains(h.Key));
  }
  void Hurt(Player v, Player a, double dmg, int w, bool head) {
    if (!v.alive || phase == "over") return;
    if (v.armor > 0) { double abs = Math.Min(v.armor, dmg * .35); v.armor -= (int)Math.Ceiling(abs * .7); if (v.armor < 0) v.armor = 0; dmg -= abs; }
    int n = Math.Max(1, (int)Math.Round(dmg)); if (a != null && a != v) a.dmgRound += Math.Min(n, v.hp); v.hp -= n; dirty = true;
    To(a, M("t", "hit", "hs", head, "k", v.hp <= 0)); To(v, M("t", "hurt", "n", n, "p", (a ?? v).pos.Arr));
    if (v.bot && a != null && v.target == null) { v.alertYaw = Math.Atan2(a.pos.x - v.pos.x, a.pos.z - v.pos.z); v.alertT = 1.8; }
    if (v.hp <= 0) Kill(v, a, w, head);
  }
  void Kill(Player v, Player a, int w, bool head) {
    v.alive = false; v.hp = 0; v.use = false; v.respawn = now + 2;
    if (w != -1) { v.d++; if (a != null && a != v) { a.k++; a.money = Math.Min(12000, a.money + (w >= 0 && w < 6 ? Weapon.All[w].reward : 300)); } }
    if (w != -1) All(M("t", "kill", "a", a == null ? 0 : a.id, "v", v.id, "w", w, "hs", head));
    v.ClearGear();
    if (bomb == 0 && carrier == v) { bomb = 1; bombPos = new V3(v.pos.x, World.AtPos(v.pos.x, v.pos.z), v.pos.z); carrier = null; }
    dirty = true;
  }
  void Throw(Player p, int kind, V3 o, V3 d) {
    if (!p.alive || !Live || kind == 0 && p.frag < 1 || kind == 1 && p.smoke < 1 || kind < 0 || kind > 1 || d.Len < .01) return;
    if (kind == 0) p.frag--; else p.smoke--; if ((o - p.Eye).Len > 2) o = p.Eye;
    nades.Add(new Nade { id = nextId++, kind = kind, p = o, v = d * (15 / d.Len) + new V3(0, 2.2, 0), t = kind == 0 ? 1.8 : 1.6, owner = p }); dirty = true;
  }
  void Blast(V3 c, double radius, double dmg, Player owner, int w) {
    All(M("t", "boom", "p", c.Arr, "r", radius));
    foreach (var q in ps.ToArray()) {
      if (!q.alive || owner != null && q.team == owner.team && q != owner) continue;
      var d = q.pos + new V3(0, .9, 0) - c; double l = d.Len; if (l > radius) continue;
      if (w == 6 && l > .5 && World.Ray(c + new V3(0, .2, 0), d * (1 / l), l) < l - .4) continue;
      Hurt(q, owner, dmg * (1 - l / radius), w, false);
    }
  }

  // ---------------------------------------------------------------- tick
  double last, nextSnap;
  public void Tick() {
    lock (L) {
      now = sw.Elapsed.TotalSeconds; double dt = Math.Min(.1, now - last); last = now;
      if (phase != "idle") {
        foreach (var p in ps.ToArray()) if (p.bot && p.alive) Bot(p, dt);
        for (int i = nades.Count - 1; i >= 0; i--) StepNade(nades[i], dt, i);
        clouds.RemoveAll(c => c.until < now);
        foreach (var p in ps) if (p.alive) { p.hist.Add(new Snap { t = now, p = p.pos, c = p.crouch }); if (p.hist.Count > 40) p.hist.RemoveAt(0); }
        Rules(dt);
      }
      if (now >= nextSnap) { nextSnap = Math.Max(nextSnap + 1 / 30.0, now); SendSnap(); }
    }
  }
  void StepNade(Nade n, double dt, int i) {
    for (int s = 0; s < 3; s++) {
      double k = dt / 3; n.v.y -= 14 * k; double nx = n.p.x + n.v.x * k, nz = n.p.z + n.v.z * k;
      if (World.AtPos(nx, n.p.z) > n.p.y + .02) n.v.x *= -.5; else n.p.x = nx;
      if (World.AtPos(n.p.x, nz) > n.p.y + .02) n.v.z *= -.5; else n.p.z = nz;
      n.p.y += n.v.y * k; double g = World.AtPos(n.p.x, n.p.z) + .06;
      if (n.p.y < g) { n.p.y = g; n.v.y = Math.Abs(n.v.y) < 1 ? 0 : -n.v.y * .4; n.v.x *= .7; n.v.z *= .7; }
    }
    n.t -= dt; if (n.t > 0) return; nades.RemoveAt(i);
    if (n.kind == 0) Blast(n.p, 7.5, 125, n.owner, 6); else { clouds.Add(new Cloud { p = n.p, until = now + 14 }); All(M("t", "puff", "p", n.p.Arr)); }
  }
  void Rules(double dt) {
    if (phase == "warm") { foreach (var p in ps) if (p.team >= 0 && !p.alive && now > p.respawn) { Spawn(p); dirty = true; } return; }
    if (phase == "freeze" && now >= until) { phase = "live"; liveAt = now; until = now + RoundT; All(M("t", "go")); }
    if ((phase == "end" || phase == "over") && now >= until) { if (phase == "over") StartMatch(); else NewRound(); return; }
    if (bomb == 1) { var t = Alive(atk).FirstOrDefault(p => (p.pos - bombPos).Len < 1.5); if (t != null) { bomb = 0; carrier = t; dirty = true; To(t, M("t", "msg", "m", "Заряд у тебя")); } }
    if (bomb == 2 && now >= boomAt) { bomb = 3; Blast(bombPos, 26, 220, null, 8); if (phase == "planted") End(atk, "Заряд взорван"); return; }
    if (phase != "live" && phase != "planted") return;
    foreach (var p in ps) {
      bool plant = phase == "live" && bomb == 0 && p == carrier && World.ZoneAt(p.pos) >= 0, defuse = phase == "planted" && bomb == 2 && !Attacks(p) && (p.pos - bombPos).Len < 1.9;
      if (!p.alive || !p.use || !plant && !defuse) { p.useT = 0; continue; }
      if (p.useT == 0) All(M("t", "use", "id", p.id)); p.useT += dt / (plant ? 3 : p.kit ? 4 : 8);
      if (p.useT < 1) continue; p.useT = 0;
      if (plant) { bomb = 2; carrier = null; bombSite = World.ZoneAt(p.pos); bombPos = new V3(p.pos.x, World.AtPos(p.pos.x, p.pos.z), p.pos.z); boomAt = until = now + FuseT; phase = "planted"; p.money += 300; foreach (var b in ps) b.goal = -1; All(M("t", "planted", "s", bombSite)); dirty = true; }
      else { bomb = 3; p.money += 300; All(M("t", "defused")); End(p.team, "Заряд обезврежен"); }
      return;
    }
    bool a = Alive(atk).Any(), d = Alive(1 - atk).Any();
    if (!d) End(atk, "Защита уничтожена"); else if (!a && phase == "live") End(1 - atk, "Атака уничтожена"); else if (phase == "live" && now >= until) End(1 - atk, "Время вышло");
  }
  void SendSnap() {
    if (clients.Count == 0) return;
    if (dirty) {
      dirty = false; var ad = Admin();
      All(M("t", "ros", "size", size, "diff", diff, "adm", ad == null ? 0 : ad.pl.id, "l", ps.Select(p => new object[] { p.id, p.name, p.team, p.bot ? 1 : 0, p.k, p.d, p.money, p.armor, p.kit ? 1 : 0, p.primary, p.frag, p.smoke }).ToArray()));
    }
    var s = js.Serialize(M("t", "n", "T", Math.Round(now, 4), "ph", phase, "l", Math.Round(Math.Max(0, until - now), 2), "sc", sc, "atk", atk, "rd", round,
      "buy", phase == "freeze" || phase == "warm" || phase == "live" && now - liveAt < BuyT,
      "P", ps.Where(p => p.team >= 0).Select(p => new object[] { p.id, Math.Round(p.pos.x, 3), Math.Round(p.pos.y, 3), Math.Round(p.pos.z, 3), Math.Round(p.yaw, 3), Math.Round(p.pitch, 3), p.crouch ? 1 : 0, p.w, p.hp, p.alive ? 1 : 0, Math.Round(p.useT, 2) }).ToArray(),
      "N", nades.Select(n => new object[] { n.id, n.kind, Math.Round(n.p.x, 2), Math.Round(n.p.y, 2), Math.Round(n.p.z, 2) }).ToArray(),
      "S", clouds.Select(c => new object[] { Math.Round(c.p.x, 2), Math.Round(c.p.y, 2), Math.Round(c.p.z, 2), Math.Round(c.until - now, 1) }).ToArray(),
      "B", new object[] { bomb, carrier == null ? 0 : carrier.id, Math.Round(bombPos.x, 2), Math.Round(bombPos.y, 2), Math.Round(bombPos.z, 2), bombSite }));
    foreach (var c in clients) c.Send(s, true);
  }

  // ---------------------------------------------------------------- bots
  static double Ang(double a) { return Math.Atan2(Math.Sin(a), Math.Cos(a)); }
  bool Sees(Player b, Player e) {
    var o = b.Eye; var d = e.pos + new V3(0, e.Height * .75, 0) - o; double l = d.Len; if (l > 70) return false;
    if (Math.Abs(Ang(Math.Atan2(d.x, d.z) - b.yaw)) > 1.1 && l > 4) return false;
    var u = d * (1 / l); if (World.Ray(o, u, l) < l - .3) return false;
    foreach (var c in clouds) { var k = c.p + new V3(0, 1.3, 0) - o; double t = Math.Max(0, Math.Min(l, k.x * u.x + k.y * u.y + k.z * u.z)); if ((k - u * t).Len < 3) return false; }
    return true;
  }
  bool Step(Player b, double dx, double dz) {
    bool ok = true; const double r = .35;
    Func<double, double, bool> free = (x, z) => World.AtPos(x - r, z - r) < .5 && World.AtPos(x + r, z - r) < .5 && World.AtPos(x - r, z + r) < .5 && World.AtPos(x + r, z + r) < .5;
    if (free(b.pos.x + dx, b.pos.z)) b.pos.x += dx; else ok = false;
    if (free(b.pos.x, b.pos.z + dz)) b.pos.z += dz; else ok = false;
    b.pos.y = World.AtPos(b.pos.x, b.pos.z); return ok;
  }
  void Turn(Player b, double yaw, double pitch, double rate) { b.yaw = Ang(b.yaw + Math.Max(-rate, Math.Min(rate, Ang(yaw - b.yaw)))); b.pitch += Math.Max(-rate, Math.Min(rate, pitch - b.pitch)); }
  int PickGoal(Player b) {
    if (bomb == 2) { if (!Attacks(b)) return World.Tile(bombPos); int t = World.Tile(bombPos), x = t % World.W, z = t / World.W; return World.RandomTile(new[] { Math.Max(1, x - 4), Math.Max(1, z - 4), Math.Min(World.W - 2, x + 4), Math.Min(World.H - 2, z + 4) }, R); }
    if (Attacks(b)) return World.RandomTile(World.Zones[planSite], R);
    return R.Next(5) == 0 ? World.RandomTile(new[] { 26, 14, 34, 19 }, R) : World.RandomTile(World.Zones[b.site], R);
  }
  void Bot(Player b, double dt) {
    b.use = false; if (phase == "freeze" || phase == "over") return;
    double[] err = { .06, .034, .018 }, reaction = { .75, .45, .26 }; double speed = Weapon.All[b.w].speed * .9;
    if (b.reload > 0) { b.reload -= dt; if (b.reload <= 0) b.ammo = Weapon.All[b.w].mag; }
    b.scan -= dt; b.alertT -= dt;
    if (b.scan <= 0) {
      b.scan = .12; var e = ps.Where(q => q.alive && q.team >= 0 && q.team != b.team && Sees(b, q)).OrderBy(q => (q.pos - b.pos).Len).FirstOrDefault();
      if (e != null && b.target == null) b.react = reaction[diff] * Rnd(.7, 1.3);
      if (e == null && b.target != null) { b.alertYaw = b.yaw; b.alertT = 1.2; }
      b.target = e;
    }
    bool defusing = bomb == 2 && !Attacks(b) && (b.pos - bombPos).Len < 1.7;
    if (b.target != null && b.target.alive) {
      var d = b.target.pos + new V3(0, b.target.Height * (diff == 2 ? .85 : .7), 0) - b.Eye; double l = d.Len, yaw = Math.Atan2(d.x, d.z), pitch = Math.Asin(d.y / l);
      Turn(b, yaw, pitch, dt * 7); b.react -= dt; b.strafeT -= dt;
      if (b.strafeT <= 0) { b.strafeT = Rnd(.4, 1.1); b.strafe = R.Next(3) - 1; }
      if (!Step(b, -Math.Cos(yaw) * b.strafe * speed * .55 * dt, Math.Sin(yaw) * b.strafe * speed * .55 * dt)) b.strafe = -b.strafe;
      if (b.react <= 0 && b.reload <= 0 && now >= b.nextShot && Math.Abs(Ang(yaw - b.yaw)) < .1) {
        var wp = Weapon.All[b.w]; double s = err[diff] * (b.strafe != 0 ? 1.3 : 1) + wp.spread; var dirs = new V3[wp.pellets]; double ey = Rnd(-s, s), ep = Rnd(-s, s);
        for (int i = 0; i < dirs.Length; i++) { double y = yaw + ey + (wp.pellets > 1 ? Rnd(-.05, .05) : 0), p = pitch + ep + (wp.pellets > 1 ? Rnd(-.05, .05) : 0); dirs[i] = new V3(Math.Sin(y) * Math.Cos(p), Math.Sin(p), Math.Cos(y) * Math.Cos(p)); }
        Fire(b, b.w, b.Eye, dirs, now); b.nextShot = now + wp.interval * (wp.auto ? 1.1 : 1.5);
        if (++b.burst >= (l > 22 ? 3 : 7)) { b.burst = 0; b.nextShot += Rnd(.25, .55); }
        if (--b.ammo <= 0) { b.reload = wp.reload; All(M("t", "rl", "id", b.id)); }
      }
      return;
    }
    if (b.ammo < Weapon.All[b.w].mag / 3 && b.reload <= 0) { b.reload = Weapon.All[b.w].reload; All(M("t", "rl", "id", b.id)); }
    if (defusing) { b.use = true; b.crouch = true; return; }
    b.crouch = false;
    if (phase == "live" && b == carrier && World.ZoneAt(b.pos) == planSite && World.Walk(World.Tile(b.pos) % World.W, World.Tile(b.pos) / World.W)) { b.use = true; b.crouch = true; return; }
    if (b.alertT > 0) { Turn(b, b.alertYaw, 0, dt * 6); if (b.alertT > .5) return; }
    if (b.goal < 0) b.goal = PickGoal(b);
    int goal = b.goal, here = World.Tile(b.pos);
    if (bomb == 1 && Attacks(b) && b == Alive(atk).Where(q => q.bot).OrderBy(q => (q.pos - bombPos).Len).FirstOrDefault()) goal = World.Tile(bombPos);
    if (!World.Walk(goal % World.W, goal / World.W)) goal = b.goal;
    var f = World.Flow(goal);
    if (f[here] == 0 && goal == b.goal && bomb != 2 || f[here] == 0 && Attacks(b)) {
      if (b.hold <= 0) b.hold = Rnd(3, 8); b.hold -= dt; if (b.hold <= 0) b.goal = -1;
      b.lookT -= dt; if (b.lookT <= 0) { b.lookT = Rnd(.8, 2); double bestL = 0; for (int i = 0; i < 6; i++) { double y = Rnd(-3.14, 3.14), l = World.Ray(b.Eye, new V3(Math.Sin(y), 0, Math.Cos(y)), 40) * Rnd(.6, 1); if (l > bestL) { bestL = l; b.lookYaw = y; } } }
      Turn(b, b.lookYaw, 0, dt * 3); return;
    }
    int bx = here % World.W, bz = here / World.W, best = f[here] * 2, nx = bx, nz = bz;
    for (int ax = -1; ax <= 1; ax++) for (int az = -1; az <= 1; az++) {
      if (ax == 0 && az == 0 || !World.Walk(bx + ax, bz + az)) continue;
      if (ax != 0 && az != 0 && (!World.Walk(bx + ax, bz) || !World.Walk(bx, bz + az))) continue;
      int v = f[(bz + az) * World.W + bx + ax] * 2 + (ax != 0 && az != 0 ? 1 : 0); if (v < best) { best = v; nx = bx + ax; nz = bz + az; }
    }
    V3 to = f[here] == 0 && bomb > 0 && goal == World.Tile(bombPos) ? bombPos : World.Center(nz * World.W + nx) + new V3(b.jx, 0, b.jz);
    double mx = to.x - b.pos.x, mz = to.z - b.pos.z, ml = Math.Sqrt(mx * mx + mz * mz); if (ml < .02) return;
    double sp = Math.Min(ml, speed * dt); if (!Step(b, mx / ml * sp, mz / ml * sp)) { b.jx *= .5; b.jz *= .5; }
    if (b.alertT <= 0) Turn(b, Math.Atan2(mx, mz), 0, dt * 6);
  }
}

static class Program {
  [DllImport("winmm.dll")] static extern int timeBeginPeriod(int ms);
  static Game game = new Game(); static byte[] page;

  static void Main(string[] args) {
    timeBeginPeriod(1); try { Console.OutputEncoding = Encoding.UTF8; Console.Title = "Полярный рубеж - сервер"; } catch { }
    bool local = args.Contains("--local"), open = !args.Contains("--no-open"); int port = 27100; int pi = Array.IndexOf(args, "--port"); if (pi >= 0 && pi + 1 < args.Length) port = int.Parse(args[pi + 1]);
    using (var r = Assembly.GetExecutingAssembly().GetManifestResourceStream("client.html")) { var m = new MemoryStream(); r.CopyTo(m); page = m.ToArray(); }
    TcpListener srv = null;
    for (int i = 0; i < 10 && srv == null; i++) { try { srv = new TcpListener(local ? IPAddress.Loopback : IPAddress.Any, port); srv.ExclusiveAddressUse = true; srv.Start(); } catch (SocketException) { srv = null; port++; } }
    if (srv == null) { Console.WriteLine("Не удалось занять порт."); Console.ReadKey(); return; }
    // Adapters with a gateway are the real network; virtual ones usually have none.
    var urls = NetworkInterface.GetAllNetworkInterfaces().Where(n => n.OperationalStatus == OperationalStatus.Up && n.NetworkInterfaceType != NetworkInterfaceType.Loopback)
      .OrderByDescending(n => n.GetIPProperties().GatewayAddresses.Any(g => g.Address.AddressFamily == AddressFamily.InterNetwork))
      .SelectMany(n => n.GetIPProperties().UnicastAddresses).Where(a => a.Address.AddressFamily == AddressFamily.InterNetwork && !a.Address.ToString().StartsWith("169.254")).Select(a => "http://" + a.Address + ":" + port).Distinct().ToArray();
    game.urls = local ? new string[0] : urls; if (local) Console.WriteLine("LAN off (--local). Would be: " + string.Join(" ", urls));
    Console.WriteLine("\n  ПОЛЯРНЫЙ РУБЕЖ: сервер запущен\n\n  Ты играешь здесь:      http://localhost:" + port + "\n  Друзья открывают в браузере:");
    foreach (var u in game.urls) Console.WriteLine("      " + u);
    Console.WriteLine("\n  Если Windows спросит про брандмауэр, разреши доступ для частных сетей.\n  Не закрывай это окно, пока идёт игра.\n");
    var tick = new Thread(() => { while (true) { try { game.Tick(); } catch (Exception e) { Console.WriteLine(e); } Thread.Sleep(12); } }); tick.IsBackground = true; tick.Start();
    // Opening the browser can block for a long time, so it must never hold up the accept loop.
    if (open) { var b = new Thread(() => { try { Process.Start("http://localhost:" + port); } catch { } }); b.IsBackground = true; b.SetApartmentState(ApartmentState.STA); b.Start(); }
    while (true) { var c = srv.AcceptTcpClient(); var t = new Thread(() => Serve(c)); t.IsBackground = true; t.Start(); }
  }
  static void Serve(TcpClient tcp) {
    Client cl = null;
    try {
      tcp.NoDelay = true; tcp.SendTimeout = 5000; tcp.ReceiveTimeout = 5000; var s = tcp.GetStream(); var sb = new StringBuilder();
      while (!sb.ToString().EndsWith("\r\n\r\n")) { int b = s.ReadByte(); if (b < 0 || sb.Length > 8192) return; sb.Append((char)b); }
      var lines = sb.ToString().Split(new[] { "\r\n" }, StringSplitOptions.None); var hd = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
      foreach (var l in lines.Skip(1)) { int i = l.IndexOf(':'); if (i > 0) hd[l.Substring(0, i).Trim()] = l.Substring(i + 1).Trim(); }
      string key, origin, host; hd.TryGetValue("Origin", out origin); hd.TryGetValue("Host", out host); var path = lines[0].Split(' ').ElementAtOrDefault(1) ?? "";
      if (!hd.TryGetValue("Sec-WebSocket-Key", out key)) { bool ok = path == "/" || path.StartsWith("/?"); Http(s, ok ? "200 OK" : "404 Not Found", ok ? page : new byte[0]); return; }
      if (origin != null && origin != "http://" + host) { Http(s, "403 Forbidden", new byte[0]); return; } // other web pages may not connect
      var acc = Convert.ToBase64String(SHA1.Create().ComputeHash(Encoding.ASCII.GetBytes(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11")));
      var h = Encoding.ASCII.GetBytes("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: " + acc + "\r\n\r\n"); s.Write(h, 0, h.Length);
      tcp.ReceiveTimeout = 180000; // browsers slow down pings from hidden tabs
      cl = new Client { tcp = tcp, s = s, local = IPAddress.IsLoopback(((IPEndPoint)tcp.Client.RemoteEndPoint).Address) }; cl.Start(); game.Join(cl);
      while (!cl.dead) {
        var a = Read(s, 2); int op = a[0] & 15; long len = a[1] & 127; if ((a[1] & 128) == 0) break;
        if (len == 126) { var e = Read(s, 2); len = e[0] << 8 | e[1]; } if (len > 8192) break;
        var mask = Read(s, 4); var d = Read(s, (int)len); for (int i = 0; i < d.Length; i++) d[i] ^= mask[i & 3];
        if (op == 8) break; if (op == 9) { cl.Raw(10, d); continue; } if (op != 1) continue;
        try { game.OnMessage(cl, Encoding.UTF8.GetString(d)); } catch (Exception e) { Console.WriteLine("Bad message: " + e.Message); }
      }
    } catch (IOException) { } catch (SocketException) { } catch (ObjectDisposedException) { } catch (InvalidOperationException) { }
    finally { if (cl != null) { game.Leave(cl); cl.Close(); } tcp.Close(); }
  }
  static byte[] Read(Stream s, int n) { var b = new byte[n]; int o = 0; while (o < n) { int k = s.Read(b, o, n - o); if (k <= 0) throw new IOException(); o += k; } return b; }
  static void Http(Stream s, string status, byte[] body) {
    var h = Encoding.ASCII.GetBytes("HTTP/1.1 " + status + "\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: " + body.Length + "\r\n\r\n"); s.Write(h, 0, h.Length); s.Write(body, 0, body.Length); s.Flush();
  }
}
