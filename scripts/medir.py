#!/usr/bin/env python3
"""Mide el ejecutable en Linux: arranque, búsqueda, RAM, CPU, despertares y bytes escritos.

Uso: scripts/medir.py [ruta del ejecutable]    (tarda unos 45 s y usa Internet)
"""
import fcntl, os, pty, re, select, statistics, struct, sys, tempfile, termios, time

EXE = sys.argv[1] if len(sys.argv) > 1 else "target/release/ytmusic-tui"
CONFIG = os.path.join(tempfile.mkdtemp(), "config.toml")
HZ = os.sysconf("SC_CLK_TCK")


def spawn():
    pid, fd = pty.fork()
    if pid == 0:
        # La terminal ya tiene su tamaño antes de arrancar el programa.
        fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 120, 0, 0))
        os.environ["TERM"] = "xterm-256color"
        os.execv(EXE, [EXE, "--config", CONFIG])
    return pid, fd


def read(fd):
    """Lo que escribe el programa. Si pregunta por las imágenes, contesta como Windows Terminal."""
    data = os.read(fd, 65536)
    # La pregunta puede llegar partida.
    if b"\x1b[c" in read.last[-2:] + data:
        os.write(fd, b"\x1b[6;20;10t\x1b[?61;4;6;7;14;21;22;23;24;28;32;42;52c")
    read.last = data
    return data


read.last = b""


def drain(fd, seconds):
    end, size = time.time() + seconds, 0
    while (left := end - time.time()) > 0:
        if select.select([fd], [], [], left)[0]:
            size += len(read(fd))
    return size


def startup():
    t = time.perf_counter()
    pid, fd = spawn()
    seen = b""
    ms = None
    # Antes de contestar a la pregunta, la «q» se perdería.
    while ms is None or b"\x1b[c" not in seen:
        seen += read(fd)
        if ms is None and "Nada en reproducción".encode() in seen:
            ms = (time.perf_counter() - t) * 1000
    os.write(fd, b"q")
    os.waitpid(pid, 0)
    os.close(fd)
    return ms


def search(fd, query):
    """Segundos desde Enter hasta que se ven los resultados."""
    os.write(fd, b"/" + b"\x7f" * 40 + query.encode())
    drain(fd, 0.3)
    os.write(fd, b"\r")
    t, seen = time.perf_counter(), b""
    # El título del grupo pasa de «(…)» al número de canciones.
    while not re.search(rb"[1-9]\d*\+?\)", seen):
        if time.perf_counter() - t > 20:
            sys.exit("la búsqueda no responde")
        if select.select([fd], [], [], 1)[0]:
            seen += read(fd)
    return time.perf_counter() - t


def field(path, name):
    return next(int(line.split()[1]) for line in open(path) if line.startswith(name))


def sample(pid, fd, name, seconds):
    def used():
        f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
        wakes = sum(field(f"/proc/{pid}/task/{t}/status", "voluntary") for t in os.listdir(f"/proc/{pid}/task"))
        return (int(f[11]) + int(f[12])) / HZ, wakes
    c0, w0 = used()
    size = drain(fd, seconds)
    c1, w1 = used()
    rss = field(f"/proc/{pid}/status", "VmRSS") / 1024
    private = sum(int(l.split()[1]) for l in open(f"/proc/{pid}/smaps_rollup") if l.startswith("Private")) / 1024
    print(f"{name:<14} RSS {rss:.1f} MB (privada {private:.1f})  CPU {(c1 - c0) / seconds * 100:.2f} %  "
          f"despertares/s {(w1 - w0) / seconds:.1f}  bytes/s {size / seconds:.0f}")


print(f"ejecutable     {os.path.getsize(EXE) / 1024:.0f} KB")
startup()
runs = [startup() for _ in range(20)]
print(f"arranque       {statistics.median(runs):.1f} ms hasta la primera pantalla (mediana de 20, máx {max(runs):.1f})")
pid, fd = spawn()
drain(fd, 1)
drain(fd, 3)
sample(pid, fd, "inicio cargado", 15)
times = [search(fd, q) for q in ("rosalia", "daft punk", "bach", "queen", "soda stereo", "miles davis")]
print(f"búsqueda       {statistics.median(times) * 1000:.0f} ms (mediana de {len(times)}, máx {max(times) * 1000:.0f})")
drain(fd, 8)
sample(pid, fd, "tras buscar", 15)
os.write(fd, b"q")
os.waitpid(pid, 0)
