//! Boundary with `runtime/be_rt.c`: source (native linking) and addresses (JIT).

pub const SOURCE: &str = include_str!("../../runtime/be_rt.c");

macro_rules! symbols {
    ($($name:ident),* $(,)?) => {
        extern "C" { $(fn $name();)* }
        /// Name and address of each runtime function (the real signatures are in the IR).
        pub fn symbols() -> Vec<(&'static str, usize)> {
            vec![$((stringify!($name), $name as *const () as usize)),*]
        }
    };
}

symbols!(
    be_flush, be_panic, be_print_int, be_print_float, be_print_bool, be_print_str,
    be_print_space, be_print_newline, be_str_concat, be_str_cmp, be_str_len,
    be_int_to_str, be_float_to_str, be_bool_to_str, be_str_to_int, be_str_to_float,
    be_float_to_int, be_ipow, be_fpow, be_fmod, be_print_uint, be_print_char, be_char_to_str,
    be_int_to_char, be_uint_to_str, be_str_to_uint, be_float_to_uint, be_upow,
    be_str_copy, be_str_none, be_str_drop, be_mem_report,
    be_opt_copy, be_str_maybe_copy, be_spawn, be_chan_new, be_chan_retain, be_chan_release, be_chan_drain,
    be_chan_free, be_chan_send, be_chan_receive, be_chan_close, be_chan_len, be_select_new,
    be_select_receive, be_select_send, be_select_timeout, be_select_wait, be_select_received, be_select_free,
    be_chan_send_s, be_chan_receive_s, be_chan_drain_s, be_select_send_s, be_select_received_s, be_err_set, be_err_take, be_error_message, be_error_text, be_print_error, be_die_error,
    be_cell_new, be_cell_drop, be_str_from_ptr,
    be_struct_new, be_struct_drop,
    be_list_new, be_list_grow, be_list_at, be_list_pop, be_list_len, be_list_free,
    be_map_new, be_map_find, be_map_at, be_map_put, be_map_remove, be_map_len,
    be_map_key_addr, be_map_value_addr, be_map_free,
);
