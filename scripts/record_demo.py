
"""Render one verified synthetic Git, CLI and Docker run as a short demo."""
import argparse
import json
from pathlib import Path
import shlex
from test_repair_replay import run


def capture(binary, wsl_distro):
    trace = []
    result = run(binary, wsl_distro, lambda args, output: trace.append(("$ " + shlex.join(args), output)))
    if any("canary" in output.lower() for _, output in trace):
        raise ValueError("A protected fixture string reached the recording")
    return trace, result


def render(trace, font_path, gif_path, cast_path):
    from PIL import Image, ImageDraw, ImageFont
    from textwrap import wrap

    font = ImageFont.truetype(str(font_path), 21)
    heading = ImageFont.truetype(str(font_path), 22)
    width, height = 1120, 440
    duration = [4900, 4800, 4700, 5100, 5000]
    if len(trace) != len(duration):
        raise ValueError("Recording has an unexpected number of steps")
    frames = []
    events = [json.dumps({"version": 2, "width": 88, "height": 17,
                         "title": "ConfigWitness verified synthetic run", "duration": sum(duration) / 1000})]
    previous = 0
    for index, (command, output) in enumerate(trace):
        image = Image.new("RGB", (width,height), "#0b1323")
        drawing = ImageDraw.Draw(image)
        drawing.rounded_rectangle((17,14,width-18,height-16),13,fill="#101c31",outline="#2b3e5c",width=2)
        drawing.rectangle((20,50,width-20,52),fill="#2b3e5c")
        drawing.text((33,22),"ConfigWitness  ·  selected terminal output",font=heading,fill="#cfe0fa")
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
        if y >= height - 16:
            raise ValueError(f"Terminal frame {index + 1} overflows")
        frames.append(image)
        events.append(json.dumps([previous / 1000, "o", "\u001b[2J\u001b[H" + command + "\r\n" + output.replace("\n","\r\n")]))
        previous += duration[index]
    frames[0].save(gif_path, save_all=True, append_images=frames[1:], duration=duration, loop=0, optimize=True)
    cast_path.write_text("\n".join(events)+"\n", encoding="utf-8")


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--wsl-distro")
    parser.add_argument("--font",type=Path,required=True)
    parser.add_argument("--gif",type=Path,required=True)
    parser.add_argument("--cast",type=Path,required=True)
    parser.add_argument("--receipt",type=Path,required=True)
    args=parser.parse_args()
    trace, result = capture(args.binary.resolve(strict=True), args.wsl_distro)
    render(trace, args.font, args.gif, args.cast)
    args.receipt.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")


if __name__=="__main__":
    main()
