import os
port = os.getenv("PORT", "80")
endpoint = os.environ["SERVICE_ENDPOINT"]
raise AssertionError("a scanner must never run this fixture")
