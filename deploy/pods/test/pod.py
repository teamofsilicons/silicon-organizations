#!/usr/bin/env python3
"""Plays the part of the pod around one copy of the server.

The server accepts plain HTTP addresses only on its own machine. So each copy shares the network of
this small program, which passes 127.0.0.1:9000-9003 on to the stand-ins. Each copy keeps its own
address there, so the stand-ins know which copy called.
"""
import socket
import sys
import threading

TO = sys.argv[1]


def copy(source, target):
    try:
        while data := source.recv(65536):
            target.sendall(data)
    except OSError:
        pass
    for end, how in ((target, socket.SHUT_WR), (source, socket.SHUT_RD)):
        try:
            end.shutdown(how)
        except OSError:
            pass


def pass_on(near, port):
    try:
        far = socket.create_connection((TO, port), timeout=10)
    except OSError:
        near.close()
        return
    with near, far:
        far.settimeout(None)
        for end in (near, far):
            end.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        back = threading.Thread(target=copy, args=(far, near), daemon=True)
        back.start()
        copy(near, far)
        back.join()


def listen(port):
    with socket.create_server(("127.0.0.1", port), backlog=256) as server:
        while True:
            threading.Thread(target=pass_on, args=(server.accept()[0], port), daemon=True).start()


for port in (9001, 9002, 9003):
    threading.Thread(target=listen, args=(port,), daemon=True).start()
listen(9000)
