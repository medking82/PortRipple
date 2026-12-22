/* Release builds abort on panic, so nothing reads the unwind tables. */
SECTIONS { /DISCARD/ : { *(.eh_frame) *(.eh_frame.*) } } INSERT AFTER .text;
