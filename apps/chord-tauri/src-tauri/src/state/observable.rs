use std::collections::HashMap;
use std::sync::Mutex;
use anyhow::Result;
use std::sync::LazyLock;

type JsonProducer = Box<dyn Fn() -> Result<serde_json::Value> + Send + Sync>;

pub static OBSERVABLES: LazyLock<Mutex<Vec<(&'static str, JsonProducer)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Reentrant, because an observer may update the state it was just told about.
pub type UpdateLock = parking_lot::ReentrantMutex<()>;

pub trait Observable: Sized + Send + Sync + 'static {
    type State: Clone + Default + serde::Serialize + Send + Sync + 'static;

    const ID: &'static str;
    const EVENT: &'static str;

    fn new(app: &mut tauri::App) -> Result<Self>;

    fn get_state(&self) -> Result<Self::State>;

    /// Replaces the state with what the callback makes of it, one update at a time. Neither the
    /// callback nor an observer may wait for the main thread: it may be waiting for this lock.
    fn set_state<T>(&self, state: T) -> Result<()>
    where
        T: FnOnce(Self::State) -> Self::State;
    /// `set_state`, except that an error leaves the state as it was.
    fn try_set_state<T>(&self, state: T) -> Result<()>
    where
        T: FnOnce(Self::State) -> Result<Self::State>;
    fn subscribe(
        &self,
        observer: observable_property::Observer<Self::State>,
    ) -> Result<observable_property::ObserverId>;
}

/// The states with these IDs, as `get_all_observable_states` gives them.
pub fn get_observable_states(ids: &[String]) -> Result<HashMap<String, serde_json::Value>> {
    let observables = OBSERVABLES.lock().expect("poisoned");

    observables.iter()
        .filter(|(id, _)| ids.iter().any(|wanted| wanted == id))
        .map(|(id, produce_json)| {
            produce_json().map(|json| (id.to_string(), json))
        })
        .collect()
}

pub fn get_all_observable_states() -> Result<HashMap<String, serde_json::Value>> {
    let observables = OBSERVABLES.lock().expect("poisoned");

    observables.iter()
        .map(|(id, produce_json)| {
            produce_json().map(|json| (id.to_string(), json))
        })
        .collect()
}

#[macro_export]
macro_rules! define_observable {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident($state:ty);
        id: $id:literal $(;)?
    ) => {
        use tauri::Emitter;

        /// We intentionally don't implement Clone so that observables always have one owner
        /// to make code easier to reason about.
        $(#[$meta])*
        $vis struct $name {
            state: ::observable_property::ObservableProperty<
                $state
            >,

            /// Held from reading the state to telling the observers, so two updates never start
            /// from the same state and observers hear of them in order. Doesn't own the data so
            /// $state stays Clone.
            updates: ::std::sync::Arc<$crate::state::UpdateLock>
        }

        impl $name {
            pub fn provide(&self) -> Self {
                Self {
                    state: self.state.clone(),
                    updates: ::std::sync::Arc::clone(&self.updates)
                }
            }
        }

        impl $crate::state::Observable for $name {
            type State = $state;

            const ID: &'static str = $id;
            const EVENT: &'static str = ::std::concat!("state:", $id);

            /// We intentionally take &mut tauri::App so that Observables can only be initialized
            /// in app setup.
            fn new(app: &mut ::tauri::App) -> ::anyhow::Result<Self> {
                use tauri::Manager;

                let handle = app.handle().clone();
                let state = <Self::State as ::std::default::Default>::default();
                let observable_property =
                    ::observable_property::ObservableProperty::new(state);

                handle.manage::<::observable_property::ObservableProperty<$state>>(observable_property.clone());
                {
                    let observable_property = observable_property.clone();
                    let mut observables = $crate::state::OBSERVABLES.lock().expect("poisoned");
                    observables.push(($id, Box::new(move || {
                        let state = observable_property.get()?;
                        Ok(serde_json::to_value(state)?)
                    })));
                }

                observable_property.subscribe(::std::sync::Arc::new(move |_, new_state| {
                    if let Err(e) = handle.emit(Self::EVENT, new_state) {
                        ::log::error!(
                            "Failed to emit {} for {}: {}",
                            Self::EVENT,
                            stringify!($name),
                            e
                        );
                    }
                }))?;

                Ok(Self {
                    state: observable_property,
                    updates: ::std::default::Default::default()
                })
            }

            fn get_state(&self) -> ::anyhow::Result<Self::State> {
                Ok(self.state.get()?)
            }

            fn set_state<T>(&self, callback: T) -> ::anyhow::Result<()>
            where
                T: ::core::ops::FnOnce(Self::State) -> Self::State
            {
                self.try_set_state(|state| Ok(callback(state)))
            }

            fn try_set_state<T>(&self, callback: T) -> ::anyhow::Result<()>
            where
                T: ::core::ops::FnOnce(Self::State) -> ::anyhow::Result<Self::State>
            {
                let _update = self.updates.lock();
                let next_state = callback(self.state.get()?)?;
                Ok(self.state.set(next_state)?)
            }

            fn subscribe(
                &self,
                observer: ::observable_property::Observer<Self::State>,
            ) -> ::anyhow::Result<observable_property::ObserverId> {
                Ok(self.state.subscribe(observer)?)
            }
        }

        impl $name {
            #[allow(dead_code)]
            pub const ID: &'static str =
                <$name as $crate::state::Observable>::ID;

            pub const EVENT: &'static str =
                <$name as $crate::state::Observable>::EVENT;
        }
    };
}

#[cfg(test)]
mod tests {
    use super::Observable;
    use observable_property::ObservableProperty;
    use std::sync::Arc;

    define_observable! {
        pub struct CounterObservable(u32);
        id: "test-counter";
    }

    fn counter() -> CounterObservable {
        CounterObservable {
            state: ObservableProperty::new(0),
            updates: Default::default(),
        }
    }

    #[test]
    fn concurrent_updates_are_all_kept_and_heard_in_order() {
        let counter = counter();
        let heard = Arc::new(parking_lot::Mutex::new(Vec::new()));
        counter
            .subscribe({
                let heard = heard.clone();
                Arc::new(move |_, count| heard.lock().push(*count))
            })
            .unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..250 {
                        counter.set_state(|count| count + 1).unwrap();
                    }
                });
            }
        });
        assert_eq!(counter.get_state().unwrap(), 1000);
        assert_eq!(*heard.lock(), (1..=1000).collect::<Vec<_>>());
    }

    #[test]
    fn an_observer_can_update_the_state_and_an_error_keeps_it() {
        let counter = Arc::new(counter());
        let observed = Arc::downgrade(&counter);
        counter
            .subscribe(Arc::new(move |_, count| {
                if *count == 1 {
                    observed.upgrade().unwrap().set_state(|count| count + 1).unwrap();
                }
            }))
            .unwrap();
        counter.set_state(|count| count + 1).unwrap();
        assert_eq!(counter.get_state().unwrap(), 2);
        assert!(counter.try_set_state(|_| anyhow::bail!("disk is full")).is_err());
        assert_eq!(counter.get_state().unwrap(), 2);
    }
}
