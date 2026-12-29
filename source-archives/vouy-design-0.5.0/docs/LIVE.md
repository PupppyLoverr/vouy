# Editing together

File, Edit together. One person starts sharing and sends the invite code to the others, who join from an
empty window. It only works between computers on the same local network. There is no server, and nothing
listens until you start it. Stop sharing and Leave close the connections. Closing the window does too.
Windows may ask whether the app may accept connections.

## What is shared

The open design, with its pictures and comments. No file paths and no other files. Anyone with the invite
code can see and change the design. Up to 8 guests.

## Changes

The host holds the design. A guest's changes are put together with the host's, layer by layer and value
by value. When two changes do not go together, the host's stays, both sides are told, and the guest's
version is saved as a file in the app's data folder. A change by someone else ends the undo history up
to that point, so that undo never takes back their work. Changes wait while you drag or type.

## Protection

The invite code holds 128 random bits from the system. Each connection makes new X25519 keys, and
HKDF-SHA256, salted with those 128 bits, gives a ChaCha20-Poly1305 key for each direction (all from the
`ring` library). Messages cannot be read or changed by others on the network, and the host shows nothing
to a connection that does not know the code. This protocol is our own arrangement of those parts and has
had no outside review. Anyone who gets the code while sharing is on can join. Every design that arrives is
checked like a file that is opened.
