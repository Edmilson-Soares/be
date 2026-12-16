//! State of a module, for the only thread that runs the program.

use std::cell::UnsafeCell;

pub struct Global<T>(UnsafeCell<T>);

// Safety: nothing here is used by another thread.
unsafe impl<T> Sync for Global<T> {}

impl<T> Global<T> {
    pub const fn new(value: T) -> Global<T> {
        Global(UnsafeCell::new(value))
    }

    /// Safety: no other reference from here is in use.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get(&self) -> &mut T {
        unsafe { &mut *self.0.get() }
    }
}
