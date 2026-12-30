# SPDX-License-Identifier: LGPL-2.1-or-later
# SOURCE 为打过补丁的 msctf/context.c。
.PHONY: grant
grant:
	awk '/^static void clear_queue\(/ || /^static HRESULT edit_store\(/ { p=1 } /^static void refresh_position\(/ || /^static void cancel_input\(/ { p=0 } p' "$(SOURCE)" > "$(CARGO_TARGET_DIR)/ime-grant.inc"
	clang -O1 -Wall -Werror -I"$(CARGO_TARGET_DIR)" -o "$(CARGO_TARGET_DIR)/ime-grant" base/tests/ime-grant.c
	"$(CARGO_TARGET_DIR)/ime-grant"
