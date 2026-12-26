//! Urządzenie w pamięci. Test zachowuje kopię uchwytu i sprawdza, co wysłano.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::Duration,
};

use ngine_core::{device::Error, protocols::reports::Port};

#[derive(Default)]
pub struct State {
    pub features: HashMap<u8, Vec<u8>>,
    pub inputs: VecDeque<Vec<u8>>,
    pub sent: Vec<Vec<u8>>,
    pub broken: bool,
    /// Odpowiedź urządzenia na wysłany raport.
    pub react: Option<fn(&mut State, &[u8])>,
}

#[derive(Clone, Default)]
pub struct Fake(pub Rc<RefCell<State>>);

impl Fake {
    pub fn new(react: fn(&mut State, &[u8])) -> Self {
        let fake = Self::default();
        fake.0.borrow_mut().react = Some(react);
        fake
    }

    pub fn sent(&self) -> Vec<Vec<u8>> {
        self.0.borrow().sent.clone()
    }

    fn accept(&mut self, report: &[u8]) -> Result<(), Error> {
        let mut state = self.0.borrow_mut();
        if state.broken {
            return Err(Error::Unavailable);
        }
        state.sent.push(report.to_vec());
        if let Some(react) = state.react {
            react(&mut state, report);
        }
        Ok(())
    }
}

impl Port for Fake {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        self.accept(report)
    }

    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        let state = self.0.borrow();
        let mut report = state.features.get(&id).cloned().ok_or(Error::Unavailable)?;
        report.truncate(length);
        Ok(report)
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        self.accept(report)
    }

    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.0.borrow_mut().inputs.pop_front())
    }

    fn pause(&mut self, _: Duration) {}
}
