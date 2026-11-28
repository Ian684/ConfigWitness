
"""Capture and render a short local demo using real CLI responses and a replay receipt."""
import argparse
import json
from pathlib import Path
import shlex
import subprocess

ROOT = Path(__file__).resolve().parent.parent


def capture(binary):
    def call(*arguments):
        return subprocess.check_output([binary, *arguments], cwd=ROOT, encoding="utf-8", timeout=15)

    trace = []
    def step(arguments, output):
        command = "$ configwitness " + shlex.join(arguments)
        trace.append((command, output))

    explain = ["explain", "PORT", "--root", "fixtures/workspace", "--scope", "service:api"]
    step(explain, call(*explain))
    witness = json.loads(call("counterexamples"))
    query = witness["queries"][0]
    first = query["witnesses"][0]
    update = first["delta"][0]
    step(["counterexamples"],
         f"{query['rule_id']}  {query['status']}  cost={first['cost']}\n"
         f"{update['key']['name']}={str(update['value']['value']['value']).lower()}\n")
    repair = ["repair", "--root", "fixtures/workspace", "--rules", "fixtures/workspace/repair.rules.json",
              "--domain", "fixtures/workspace/repair.domain.json", "--finding", "published-port", "--allow", ".env.example"]
    candidate = json.loads(call(*repair))["candidates"][0]
    step(repair, candidate["patch"])
    evidence = json.loads((ROOT / "benchmarks/raw/repair-replay-windows-wsl-20261128.json").read_text(encoding="utf-8"))
    outcome = evidence["replay"]
    trace.append((
        "$ read recorded synthetic cache replay",
        f"Docker Engine {outcome['runtime']}\n"
        f"witness  {outcome['status']}\nrepair   {outcome['repair_status']}\n"
        f"oracle   {outcome['oracle']}\n",
    ))
    if any("canary" in output.lower() for _,output in trace):
        raise ValueError("A protected fixture string reached the recording")
    return trace


def render(trace, font_path, gif_path, cast_path):
    from PIL import Image, ImageDraw, ImageFont
    from textwrap import wrap

    font = ImageFont.truetype(str(font_path), 21)
    heading = ImageFont.truetype(str(font_path), 22)
    width, height = 1120, 420
    total_ms = 21000
    duration = [4800, 4800, 5700, 5700]
    frames = []
    events = [json.dumps({"version":2,"width":88,"height":16,"title":"ConfigWitness local demo","duration":total_ms / 1000})]
    previous = 0
    for index, (command, output) in enumerate(trace):
        image = Image.new("RGB", (width,height), "#0b1323")
        drawing = ImageDraw.Draw(image)
        drawing.rounded_rectangle((17,14,width-18,height-16),13,fill="#101c31",outline="#2b3e5c",width=2)
        drawing.rectangle((20,50,width-20,52),fill="#2b3e5c")
        drawing.text((33,22),"ConfigWitness  ·  local terminal",font=heading,fill="#cfe0fa")
        drawing.text((width-132,23),f"{index+1} / {len(trace)}",font=font,fill="#89abc6")
        y = 69
        for line in wrap(command, width=84, subsequent_indent="  "):
            drawing.text((36,y),line,font=font,fill="#8cbbff")
            y += 26
        y += 10
        for line in output.splitlines():
            color = "#dde8f7"
            if line.startswith("+") and not line.startswith("+++"):
                color = "#8be1b6"
            if line.startswith("-") and not line.startswith("---"):
                color = "#ffabaf"
            for fragment in wrap(line, width=84, drop_whitespace=False) or [""]:
                drawing.text((36,y),fragment,font=font,fill=color)
                y += 25
        frames.append(image)
        events.append(json.dumps([previous / 1000, "o", "\u001b[2J\u001b[H" + command + "\r\n" + output.replace("\n","\r\n")]))
        previous += duration[index]
    frames[0].save(gif_path, save_all=True, append_images=frames[1:], duration=duration, loop=0, optimize=True)
    cast_path.write_text("\n".join(events)+"\n", encoding="utf-8")


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--font",type=Path,required=True)
    parser.add_argument("--gif",type=Path,required=True)
    parser.add_argument("--cast",type=Path,required=True)
    args=parser.parse_args()
    render(capture(args.binary.resolve(strict=True)),args.font,args.gif,args.cast)


if __name__=="__main__":
    main()
