/* The C side of be:test (std/test.bex). */
void be_die_error(const char *message); /* runtime/be_rt.c */
void be_test_fail(const char *message) { be_die_error(message); }
