#!/usr/bin/env python3
"""Mide el ejecutable en Linux: arranque, RAM, CPU, despertares y bytes escritos.

Uso: scripts/medir.py [ruta del ejecutable]    (tarda unos 50 s)
"""
import fcntl, os, pty, select, statistics, struct, sys, tempfile, termios, time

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


def drain(fd, seconds):
    end, size = time.time() + seconds, 0
    while (left := end - time.time()) > 0:
        if select.select([fd], [], [], left)[0]:
            size += len(os.read(fd, 65536))
    return size


def startup():
    t = time.perf_counter()
    pid, fd = spawn()
    seen = b""
    while "Nada en reproducción".encode() not in seen:
        seen += os.read(fd, 65536)
    ms = (time.perf_counter() - t) * 1000
    os.write(fd, b"q")
    os.waitpid(pid, 0)
    os.close(fd)
    return ms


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
sample(pid, fd, "reposo", 20)
os.write(fd, b"\t\r")
drain(fd, 1)
sample(pid, fd, "reproduciendo*", 20)
print("* reloj simulado: la Fase 1 no tiene audio")
os.write(fd, b"q")
os.waitpid(pid, 0)
