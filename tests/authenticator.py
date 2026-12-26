"""a stand-in for microsoft authenticator, using only python's standard library."""
from base64 import b32decode
from hmac import digest
from time import sleep, time


def code(secret: str, steps: int = 0) -> str:
    """the code the app shows now, or some 30-second steps away."""
    # don't start right before the code changes, or "now" is over by the time it's checked
    if (left := 30 - time() % 30) < 3:
        sleep(left)
    counter = int(time() // 30) + steps
    mac = digest(b32decode(secret), counter.to_bytes(8, "big"), "sha1")
    at = mac[-1] & 15
    return f"{(int.from_bytes(mac[at:at + 4], 'big') & 0x7fffffff) % 10**6:06}"


def wrong(secret: str) -> str:
    """a code that can't be right at the moment."""
    near = {code(secret, steps) for steps in range(-2, 3)}
    return next(guess for guess in ("111111", "222222", "333333", "444444", "555555", "666666") if guess not in near)
