
import argparse
from pathlib import Path

from configwitness import Client

parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("workspace", type=Path)
args = parser.parse_args()
client = Client(args.binary)
report = client.explain(args.workspace, "PORT", scope="service:api")
for entry in report["matches"]:
    print(entry["key"]["owner"], entry["value"]["state"])
