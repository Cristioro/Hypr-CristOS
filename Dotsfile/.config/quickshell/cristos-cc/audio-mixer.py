#!/usr/bin/env python3
"""Datos y acciones del mezclador PulseAudio compatible con PipeWire."""
import json
import os
import subprocess
import sys
from collections import Counter, defaultdict


def pactl(*args):
    return subprocess.run(
        ["pactl", *map(str, args)], capture_output=True, text=True, check=True,
        env={**os.environ, "LC_ALL": "C"}, encoding="utf-8",
    ).stdout


def output_label(device, port):
    description = port.get("description")
    if description in (None, "", "(null)"):
        description = {
            "analog-output-headphones": "Auriculares",
            "analog-output-lineout": "Salida de línea",
            "analog-output-speaker": "Altavoces",
        }.get(port.get("name"))
    if description and description != device:
        return f"{description} · {device}"
    return device


def snapshot():
    inputs = json.loads(pactl("-f", "json", "list", "sink-inputs"))
    sinks = json.loads(pactl("-f", "json", "list", "sinks"))
    default_sink = pactl("get-default-sink").strip() if sinks else ""
    outputs = []
    routes = []
    for sink in sinks:
        name = sink["name"]
        device = sink.get("properties", {}).get("device.description")
        if device in (None, "", "(null)"):
            device = sink.get("description")
        if device in (None, "", "(null)"):
            device = name
        active_port = sink.get("active_port")
        ports = sink.get("ports") or []
        active = next((port for port in ports if port.get("name") == active_port), {})
        outputs.append({"index": int(sink["index"]), "name": name,
                        "description": output_label(device, active)})
        selectable = [
            port for port in ports
            if port.get("availability") != "not available" or port is active
        ]
        for port in selectable or [{}]:
            routes.append({
                "name": name,
                "port": port.get("name", ""),
                "description": output_label(device, port),
                "active": name == default_sink and (not port or port is active),
            })
    names = {s["index"]: s["description"] for s in outputs}
    inputs.sort(key=lambda s: s["index"])
    app_names = [
        s.get("properties", {}).get("application.name") or "Aplicación"
        for s in inputs
    ]
    counts = Counter(app_names)
    seen = defaultdict(int)
    streams = []
    for s, app in zip(inputs, app_names):
        seen[app] += 1
        props = s.get("properties", {})
        title = props.get("media.name", "")
        if title.lower() in ("playback", "audio stream", app.lower()):
            title = ""
        values = [v.get("value", 0) for v in s.get("volume", {}).values()]
        volume = round(max(values, default=0) * 100 / 65536)
        streams.append({
            "streamId": int(s["index"]),
            "app": app + (f" {seen[app]}" if counts[app] > 1 else ""),
            "title": title,
            "volume": volume,
            "muted": bool(s.get("mute")),
            "sinkId": int(s["sink"]),
            "sinkName": names.get(int(s["sink"]), "Salida desconocida"),
            "paused": bool(s.get("corked")),
        })
    return {"ok": True, "streams": streams, "sinks": outputs, "routes": routes}


def main():
    if len(sys.argv) == 1:
        try:
            print(json.dumps(snapshot(), ensure_ascii=False))
        except (OSError, subprocess.CalledProcessError, ValueError, KeyError) as exc:
            print(json.dumps({"ok": False, "error": str(exc), "streams": [], "sinks": []}))
        return

    try:
        action, stream = sys.argv[1:3]
        if action == "default" and len(sys.argv) in (3, 4):
            if len(sys.argv) == 4:
                pactl("set-sink-port", stream, sys.argv[3])
            pactl("set-default-sink", stream)
            return

        stream = int(stream)
        if stream < 0:
            raise ValueError("Flujo inválido")
        if action == "volume" and len(sys.argv) == 4:
            value = max(0, min(100, int(sys.argv[3])))
            pactl("set-sink-input-volume", stream, f"{value}%")
        elif action == "mute" and len(sys.argv) == 3:
            pactl("set-sink-input-mute", stream, "toggle")
        elif action == "move" and len(sys.argv) == 4:
            sink = int(sys.argv[3])
            if sink < 0:
                raise ValueError("Salida inválida")
            pactl("move-sink-input", stream, sink)
        else:
            raise ValueError("Acción inválida")
    except (OSError, subprocess.CalledProcessError, ValueError) as exc:
        message = "El flujo o dispositivo puede que ya no esté disponible."
        try:
            subprocess.run(["notify-send", "-a", "Mezclador", "-u", "critical",
                            "No se pudo cambiar el audio", message], check=False)
        except OSError:
            pass
        print(f"Mezclador: {exc}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
