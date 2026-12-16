# Behavior contracts

Contracts state observable behavior and invariants that must survive implementation changes. Usage guides explain how to operate the desktop; code explains implementation; tests verify behavior. Link to the owning contract rather than copying its rules.

- [File operations and selection](files.md)
- [Session lock](session-lock.md)

Add a contract only when behavior is important to preserve and usage guidance or existing tests do not sufficiently express it. Distinguish current verified behavior from proposed changes; do not turn an assumption into a requirement. Keep contracts concise and connect them to relevant tests.
