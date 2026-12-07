"""Private PAM conversation fixture and lock policy checks."""


def helper_for(desktop):
    # Model both PAM operations in one transaction on a private account.
    helper = desktop.home / "check-journey-password"
    helper.write_text(
        "#!/usr/bin/env python3\nfrom pathlib import Path\nimport sys\n"
        "home = Path(__file__).parent\n"
        "assert sys.argv[1] == 'stilra-lock' and sys.argv[3:] == ['authenticate', 'acct_mgmt']\n"
        "answer = sys.stdin.buffer.read()\n"
        "matched = answer == b'journey\\n' or (not answer and (home / 'finger-match').exists())\n"
        "sys.exit(not matched or (home / 'account-denied').exists())\n"
    )
    helper.chmod(0o700)

    return helper


def check_fingerprint(desktop, lines, center, baseline):
    desktop.step("deny a matched fingerprint for a restricted account")
    finger = desktop.home / "finger-match"
    restricted = desktop.home / "account-denied"
    finger.touch()
    restricted.touch()
    desktop.key("Return")
    next(line for line in lines if line == b"denied\n")
    restricted.unlink()
    desktop.step("unlock with a PAM-approved fingerprint")
    desktop.key("Return")
    desktop.golden(center, baseline, tolerance=2)
    finger.unlink()
