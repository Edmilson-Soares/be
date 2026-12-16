//! Boundary with `crates/be-std`, the runtime and the native side of `be:*`: its addresses, for the JIT.

use be_std as _; // linked for its functions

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
    be_opt_copy, be_str_maybe_copy, be_spawn, be_spawn_free, be_count, be_tasks_end, be_chan_new, be_chan_retain, be_chan_release, be_chan_drain,
    be_chan_free, be_chan_send, be_chan_receive, be_chan_close, be_chan_len, be_select_new,
    be_select_receive, be_select_send, be_select_timeout, be_select_wait, be_select_received, be_select_free,
    be_chan_send_s, be_chan_receive_s, be_chan_drain_s, be_select_send_s, be_select_received_s, be_err_set, be_err_take, be_error_message, be_error_text, be_print_error, be_die_error,
    be_cell_new, be_cell_drop, be_str_from_ptr,
    be_struct_new, be_struct_drop,
    be_list_new, be_list_grow, be_list_at, be_list_pop, be_list_len, be_list_free,
    be_map_new, be_map_find, be_map_at, be_map_put, be_map_remove, be_map_len,
    be_map_key_addr, be_map_value_addr, be_map_free,
    be_bytes_zeros, be_bytes_from_text, be_bytes_from_list, be_bytes_copy, be_bytes_free, be_bytes_len, be_bytes_get,
    be_bytes_set, be_bytes_push, be_bytes_append, be_bytes_clear, be_bytes_fill, be_bytes_equal, be_bytes_slice,
    be_bytes_find, be_bytes_starts, be_bytes_ends, be_print_bytes, be_bytes_decode, be_bytes_problem, be_bytes_text,
    be_bytes_read, be_bytes_write, be_bytes_read_float, be_bytes_write_float,
    // be:test
    be_test_fail,
    // be:math
    be_math_acos, be_math_acosh, be_math_asin, be_math_asinh, be_math_atan, be_math_atan2,
    be_math_atanh, be_math_band, be_math_bor, be_math_bxor, be_math_cbrt, be_math_ceil,
    be_math_clz, be_math_cos, be_math_cosh, be_math_ctz, be_math_exp, be_math_exp2,
    be_math_expm1, be_math_fail, be_math_floor, be_math_hypot, be_math_log, be_math_log10,
    be_math_log1p, be_math_log2, be_math_popcount, be_math_pow, be_math_random, be_math_random_int,
    be_math_round, be_math_seed, be_math_shl, be_math_shr, be_math_sin, be_math_sinh,
    be_math_sqrt, be_math_tan, be_math_tanh, be_math_trunc, be_math_ushr,
    // be:io
    be_io_arch, be_io_args, be_io_basename, be_io_chdir, be_io_command, be_io_command_argument, be_io_command_env, be_io_command_cwd, be_io_command_input,
    be_io_command_timeout, be_io_command_start, be_io_child_done, be_io_child_result, be_io_child_timed_out, be_io_child_pid,
    be_io_child_kill, be_io_environment, be_io_unset_env, be_io_exec_path, be_io_copy,
    be_io_cores, be_io_cwd, be_io_dirname, be_io_env, be_io_exit, be_io_extname, be_io_fsync,
    be_io_glob, be_io_is_absolute, be_io_is_inside, be_io_item, be_io_item_count, be_io_kind, be_io_list, be_io_mkdir, be_io_modified,
    be_io_move, be_io_normalize, be_io_os, be_io_pid, be_io_print, be_io_problem, be_io_read, be_io_stdin_take, be_io_is_terminal,
    be_io_real, be_io_remove, be_io_remove_all, be_io_set_env, be_io_size, be_io_split_lines, be_io_stem,
    be_io_stderr, be_io_temp_dir, be_io_text, be_io_write, be_io_write_atomic, be_io_read_bytes, be_io_data,
    // be:json
    be_json_fail, be_json_integer, be_json_next, be_json_number, be_json_out, be_json_out_line,
    be_json_out_raw, be_json_out_start, be_json_out_text, be_json_path, be_json_problem, be_json_start,
    be_json_step_index, be_json_step_is_index, be_json_step_name, be_json_stop, be_json_token,
    // be:net
    be_net_accept, be_net_address, be_net_bind, be_net_close, be_net_connect, be_net_finish, be_net_is_open,
    be_net_listen, be_net_next_line, be_net_problem, be_net_read, be_net_read_all, be_net_read_bytes,
    be_net_read_line, be_net_receive, be_net_resolve, be_net_send, be_net_sender, be_net_set_timeout,
    be_net_read_some, be_net_data, be_net_text, be_net_udp_connect, be_net_write,
    // be:http
    be_http_busy, be_http_close, be_http_is_closed, be_http_server, be_http_encode, be_http_form, be_http_header, be_http_is_quiet, be_http_item, be_http_item_count, be_http_join, be_http_persistent,
    be_http_problem, be_http_read, be_http_body, be_http_send, be_http_start, be_http_status, be_http_target, be_http_url,
    // be:signal
    be_signal_name, be_signal_next, be_signal_watch,
    // the methods of text
    be_text_out, be_text_item, be_text_case, be_text_trim, be_text_split, be_text_lines,
    be_text_chars, be_text_find, be_text_find_last, be_text_starts, be_text_ends, be_text_replace,
    be_text_repeat, be_text_slice, be_text_pad, be_text_begin, be_text_add,
    // be:time
    be_time_days, be_time_format, be_time_local_offset, be_time_monotonic, be_time_now, be_time_parse, be_time_parse_format, be_time_parsed_ms, be_time_parsed_offset, be_time_part, be_time_week,
);

/// Runs `f`, a program in this process: these are the arguments that `be:io` gives it.
pub fn with_program_args<R>(args: &[String], f: impl FnOnce() -> R) -> R {
    be_std::system::io::set_program_args(Some(args.iter().map(Into::into).collect()));
    let result = f();
    be_std::system::io::set_program_args(None);
    result
}
