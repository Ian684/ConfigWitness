"""Independent synthetic runtime used by the preregistered policy evaluation."""

import json
import sys


def outcomes(policy, env):
    if policy == "offline-routing":
        destination_ok = env["MODE"] == "relay" or env["SINK"] == "local"
        return destination_ok, env["MODE"] == "offline" and env["AUDIT"] == "on"
    if policy == "schema-handshake":
        accepted = {"json": "json", "cbor": "cbor"}
        return accepted[env["CONSUMER"]] == env["PRODUCER"], env["CONSUMER"] == "json"
    if policy == "maintenance-drain":
        if env["MODE"] != "maintenance":
            return True, False
        return env["QUEUE"] == "drain" and int(env["RETRIES"]) == 0, True
    raise ValueError(f"Unregistered fixture policy {policy!r}")


if __name__ == "__main__":
    json.dump(outcomes(sys.argv[1], json.load(sys.stdin)), sys.stdout)
