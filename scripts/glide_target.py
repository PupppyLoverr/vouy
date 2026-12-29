"""Glide test window. Accepts commands only over its parent's private pipe."""
import queue
import sys
import threading
import tkinter as tk

commands = queue.Queue()


def read_commands():
    for line in sys.stdin:
        commands.put(line.strip())
    commands.put("quit")


def respond(event):
    canvas.itemconfigure(target, fill="#12e4ac")


def poll():
    try:
        command = commands.get_nowait()
    except queue.Empty:
        win.after(1, poll)
        return
    if command == "quit":
        win.destroy()
        return
    if command == "click":
        canvas.event_generate("<Button-1>", x=x[0], y=100)
        canvas.event_generate("<ButtonRelease-1>", x=x[0], y=100)
        assert canvas.itemcget(target, "fill") == "#12e4ac"
    else:
        x[0] = 40 + (int(command) * 83) % 320
        canvas.coords(target, x[0]-24, 76, x[0]+24, 124)
        canvas.itemconfigure(target, fill="#f00c50")
    win.update_idletasks()
    print("drawn", flush=True)
    win.after(1, poll)


win = tk.Tk()
win.geometry("+200+200")
win.title("Glide local timing test")
win.attributes("-topmost", True)
canvas = tk.Canvas(win, width=400, height=200, bg="#181818")
canvas.pack()
x = [40]
target = canvas.create_rectangle(16, 76, 64, 124, fill="#181818", outline="")
canvas.bind("<Button-1>", respond)
threading.Thread(target=read_commands, daemon=True).start()
win.after(100, poll)
win.after(180000, win.destroy)
win.mainloop()
