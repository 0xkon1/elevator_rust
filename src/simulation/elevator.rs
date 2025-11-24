//! Defines the Elevator component and its behavior.
//!
//! Each elevator runs in its own asynchronous task, managing its state,
//! simulating movement and door operations, and communicating with the
//! central `Controller` via message channels.

use std::collections::BTreeSet;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::sleep;
use log::{info, warn, error, debug};

use crate::simulation::types::{
    ElevatorId, Floor, PassengerId, Direction, DoorState, ElevatorState,
    ElevatorStatus, MAX_PASSENGERS_PER_ELEVATOR,
};

/// Commands that the `Controller` sends to an `Elevator` to direct its actions.
#[derive(Debug, Clone)]
pub enum ElevatorCommand {
    /// Instructs the elevator to move to a specific floor.
    GoToFloor(Floor),
    /// Instructs the elevator to open its doors at the current floor.
    OpenDoors,
    /// Instructs the elevator to close its doors at the current floor.
    CloseDoors,
    /// Adds a passenger to the elevator. This happens when a passenger
    /// successfully enters the elevator from a floor.
    AddPassenger(PassengerId, Floor), // PassengerId and their destination floor
    /// Removes a passenger from the elevator. This happens when a passenger
    /// successfully exits the elevator at their destination floor.
    RemovePassenger(PassengerId),
    /// A periodic tick to allow the elevator to update its internal state,
    /// check for door timeouts, or advance simulation time for internal processes.
    Tick,
}

/// Events that an `Elevator` sends back to the `Controller` to report
/// its current status or significant occurrences.
#[derive(Debug, Clone)]
pub enum ElevatorEvent {
    /// The elevator has successfully arrived and stopped at a specific floor.
    ArrivedAtFloor(ElevatorId, Floor),
    /// The elevator's doors have completed their opening sequence and are fully open.
    DoorsOpened(ElevatorId, Floor),
    /// The elevator's doors have completed their closing sequence and are fully closed.
    DoorsClosed(ElevatorId, Floor),
    /// A passenger has successfully entered this elevator.
    PassengerEntered(ElevatorId, PassengerId),
    /// A passenger has successfully exited this elevator.
    PassengerExited(ElevatorId, PassengerId),
    /// A comprehensive update of the elevator's current status,
    /// primarily used for UI updates or detailed state synchronization with the controller.
    StatusUpdate(ElevatorId, ElevatorStatus),
}

/// Represents an elevator cabin within the simulation.
/// Each `Elevator` instance runs as an independent asynchronous task.
pub struct Elevator {
    pub id: ElevatorId,
    pub status: ElevatorStatus,
    /// Receiver for commands sent from the `Controller`.
    command_rx: mpsc::Receiver<ElevatorCommand>,
    /// Sender for events to report back to the `Controller`.
    event_tx: mpsc::Sender<ElevatorEvent>,
    /// Timer to manage door open duration before automatic closing (S4).
    door_open_timer: Option<tokio::time::Instant>,
    move_progress_ticks: u32,
    door_progress_ticks: u32,
}

impl Elevator {
    /// Creates a new `Elevator` instance.
    ///
    /// # Arguments
    ///
    /// * `id` - The unique identifier for this elevator.
    /// * `command_rx` - The receiving end of the MPSC channel for `ElevatorCommand`s.
    /// * `event_tx` - The sending end of the MPSC channel for `ElevatorEvent`s.
    pub fn new(
        id: ElevatorId,
        command_rx: mpsc::Receiver<ElevatorCommand>,
        event_tx: mpsc::Sender<ElevatorEvent>,
    ) -> Self {
        Elevator {
            id,
            status: ElevatorStatus {
                id,
                current_floor: 0, // All elevators start at floor 0
                target_floor: None,
                direction: Direction::None,
                door_state: DoorState::Closed,
                state: ElevatorState::Stopped, // Added missing field
                current_passengers: BTreeSet::new(),
                max_passengers: MAX_PASSENGERS_PER_ELEVATOR,
                cabin_calls: BTreeSet::new(),
            },
            command_rx,
            event_tx,
            door_open_timer: None,
            move_progress_ticks: 0,
            door_progress_ticks: 0,
        }
    }

    /// The main asynchronous loop for the elevator.
    ///
    /// This method continuously listens for commands from the controller and
    /// periodically updates its internal state, simulating movement, door operations,
    /// and handling timeouts.
    pub async fn run(&mut self) {
        info!("Elevator {} started on floor {}", self.id, self.status.current_floor);
        self.send_status_update(); // Initial status update

        loop {
            let mut events_to_send: Vec<ElevatorEvent> = Vec::new();

            tokio::select! {
                command = self.command_rx.recv() => {
                    if let Some(cmd) = command {
                        events_to_send.extend(self.handle_command(cmd)); // Call non-async handle_command
                    } else {
                        info!("Elevator {} command channel closed, shutting down.", self.id);
                        break;
                    }
                }
                _ = sleep(Duration::from_millis(100)) => {
                    events_to_send.extend(self.handle_tick()); // Call non-async handle_tick
                }
            }

            // Send all collected events after processing command/tick
            for event in events_to_send {
                if let Err(e) = self.event_tx.try_send(event) {
                    error!("Elevator {} failed to send event: {}", self.id, e);
                }
            }
        }
    }

    fn handle_command(&mut self, command: ElevatorCommand) -> Vec<ElevatorEvent> { // No longer async, returns events
        info!("Elevator {} received command: {:?}", self.id, command);
        let mut events: Vec<ElevatorEvent> = Vec::new();

        match command {
            ElevatorCommand::GoToFloor(target_floor) => {
                events.extend(self.move_to_floor(target_floor)); // Call non-async version
            }
            ElevatorCommand::OpenDoors => {
                events.extend(self.open_doors()); // Call non-async version
            }
            ElevatorCommand::CloseDoors => {
                events.extend(self.close_doors()); // Call non-async version
            }
            ElevatorCommand::AddPassenger(passenger_id, destination_floor) => {
                if self.status.current_passengers.len() < self.status.max_passengers { // S5
                    self.status.current_passengers.insert(passenger_id);
                    self.status.cabin_calls.insert(destination_floor); // F3.2, P3
                    info!("Elevator {} added passenger {} (dest: {})", self.id, passenger_id, destination_floor);
                    self.send_event(ElevatorEvent::PassengerEntered(self.id, passenger_id)); // Send event
                    self.send_status_update(); // Send status update
                } else {
                    warn!("Elevator {} is full ({} passengers), cannot add passenger {}",
                          self.id, self.status.current_passengers.len(), passenger_id);
                }
            }
            ElevatorCommand::RemovePassenger(passenger_id) => {
                if self.status.current_passengers.remove(&passenger_id) {
                    info!("Elevator {} removed passenger {}", self.id, passenger_id);
                    self.send_event(ElevatorEvent::PassengerExited(self.id, passenger_id)); // Send event
                    // Remove cabin call if this passenger was the last one for this destination
                    self.status.cabin_calls.remove(&self.status.current_floor);
                    self.send_status_update(); // Send status update
                } else {
                    warn!("Elevator {} tried to remove non-existent passenger {}", self.id, passenger_id);
                }
            }
            ElevatorCommand::Tick => {
                events.extend(self.handle_tick()); // Call non-async version
            }
        }
        events
    }

    fn handle_tick(&mut self) -> Vec<ElevatorEvent> { // No longer async, returns events
        let mut events: Vec<ElevatorEvent> = Vec::new();

        // Door timeout logic (S4)
        if self.status.door_state == DoorState::Open {
            if let Some(opened_time) = self.door_open_timer {
                if opened_time.elapsed() >= Duration::from_secs(5) {
                    info!("Elevator {} doors timed out, initiating close sequence.", self.id);
                    events.extend(self.close_doors()); // Call non-async version
                }
            }
        }

        // Door Opening/Closing progress
        match self.status.door_state {
            DoorState::Opening => {
                self.door_progress_ticks += 1;
                if self.door_progress_ticks >= 10 { // 10 ticks = 1 second for door operation
                    self.status.door_state = DoorState::Open;
                    self.door_open_timer = Some(tokio::time::Instant::now());
                    info!("Elevator {} doors open at floor {}", self.id, self.status.current_floor);
                    self.send_status_update();
                    events.push(ElevatorEvent::DoorsOpened(self.id, self.status.current_floor)); // Add event
                    self.door_progress_ticks = 0;
                }
            }
            DoorState::Closing => {
                self.door_progress_ticks += 1;
                if self.door_progress_ticks >= 10 { // 10 ticks = 1 second for door operation
                    self.status.door_state = DoorState::Closed;
                    self.status.state = ElevatorState::Stopped; // After closing, it's stopped unless moving
                    info!("Elevator {} doors closed at floor {}", self.id, self.status.current_floor);
                    self.send_status_update();
                    events.push(ElevatorEvent::DoorsClosed(self.id, self.status.current_floor)); // Add event
                    self.door_progress_ticks = 0;
                }
            }
            _ => {} // Do nothing if doors are Open or Closed
        }

        // Movement logic
        if self.status.state == ElevatorState::Moving {
            let mut current_floor_reached_target = false;

            self.move_progress_ticks += 1;
            if self.move_progress_ticks >= 20 { // 20 ticks = 2 seconds per floor (100ms tick * 20 = 2s)
                self.move_progress_ticks = 0; // Reset for next floor increment

                let current_floor_i8 = self.status.current_floor as i8;
                let target_floor_i8 = self.status.target_floor.unwrap() as i8; // Assume always Some when Moving

                if current_floor_i8 < target_floor_i8 {
                    self.status.current_floor += 1;
                } else if current_floor_i8 > target_floor_i8 {
                    self.status.current_floor -= 1;
                }
                info!("Elevator {} moving. Current floor: {}", self.id, self.status.current_floor);
                self.send_status_update(); // Send status with new current_floor (and still Moving state)
            }

            // Check for target floor reached after potential current_floor update
            debug!("Elevator {} current_floor: {}, target_floor: {:?}. Condition result: {}", self.id, self.status.current_floor, self.status.target_floor, self.status.current_floor == self.status.target_floor.unwrap());
            if self.status.current_floor == self.status.target_floor.unwrap() {
                current_floor_reached_target = true;
            }
            
            if current_floor_reached_target {
                info!("Elevator {} arrived at floor {}", self.id, self.status.current_floor);
                debug!("Elevator {} transitioning to Stopped state at floor {}", self.id, self.status.current_floor);
                self.status.state = ElevatorState::Stopped;
                self.status.target_floor = None;
                self.status.direction = Direction::None;
                self.send_status_update(); // Send the STOPPED status
                events.push(ElevatorEvent::ArrivedAtFloor(self.id, self.status.current_floor)); // Add event
            }
        }
        events
    }

    fn move_to_floor(&mut self, target_floor: Floor) -> Vec<ElevatorEvent> { // No longer async, returns events
        let mut events: Vec<ElevatorEvent> = Vec::new();

        // S1: Doors must be closed before moving.
        if self.status.door_state != DoorState::Closed {
            warn!("Elevator {} cannot move from floor {} to {} with doors {:?}. Doors must be closed.",
                  self.id, self.status.current_floor, target_floor, self.status.door_state);
            return events; // Return empty vec
        }

        if self.status.current_floor == target_floor {
            info!("Elevator {} already at target floor {}. No movement needed.", self.id, target_floor);
            self.status.direction = Direction::None;
            self.send_status_update();
            events.push(ElevatorEvent::ArrivedAtFloor(self.id, target_floor)); // Add event
            return events;
        }

        info!("Elevator {} initiating move from floor {} to floor {}",
              self.id, self.status.current_floor, target_floor);

        self.status.target_floor = Some(target_floor);
        self.status.state = ElevatorState::Moving;
        self.status.direction = if target_floor > self.status.current_floor {
            Direction::Up
        } else {
            Direction::Down
        };
        self.send_status_update();
        self.move_progress_ticks = 0; // Reset movement progress
        events
    }

    fn open_doors(&mut self) -> Vec<ElevatorEvent> { // No longer async, returns events
        let mut events: Vec<ElevatorEvent> = Vec::new();

        if self.status.door_state == DoorState::Open || self.status.door_state == DoorState::Opening {
            info!("Elevator {} doors already open or in the process of opening.", self.id);
            return events;
        }
        info!("Elevator {} starting to open doors at floor {}", self.id, self.status.current_floor);
        self.status.door_state = DoorState::Opening; // Z2
        self.status.state = ElevatorState::Holding; // Z1 - holding while doors operate
        self.send_status_update();
        self.door_progress_ticks = 0; // Reset door progress
        events
    }

    fn close_doors(&mut self) -> Vec<ElevatorEvent> { // No longer async, returns events
        let mut events: Vec<ElevatorEvent> = Vec::new();

        if self.status.door_state == DoorState::Closed || self.status.door_state == DoorState::Closing {
            info!("Elevator {} doors already closed or in the process of closing.", self.id);
            return events;
        }

        // S6: Check for passenger overload or obstructions
        if self.status.current_passengers.len() > self.status.max_passengers {
            warn!("Elevator {} is overloaded ({} passengers). Doors will not close.",
                  self.id, self.status.current_passengers.len());
            self.send_status_update(); // Update UI to show overload
            events.extend(self.open_doors()); // Doors reopen if overloaded as per S6
            return events;
        }
        
        info!("Elevator {} starting to close doors at floor {}", self.id, self.status.current_floor);
        self.status.door_state = DoorState::Closing; // Z2
        self.door_open_timer = None; // Reset timer as doors are no longer open
        self.send_status_update();
        self.door_progress_ticks = 0; // Reset door progress
        events
    }

    /// Sends the current `ElevatorStatus` to the controller.
    fn send_status_update(&self) { // No longer async
        if let Err(e) = self.event_tx.try_send(ElevatorEvent::StatusUpdate(self.id, self.status.clone())) { // Use try_send
            error!("Elevator {} failed to send status update: {}", self.id, e);
        }
    }

    /// Sends a generic `ElevatorEvent` to the controller.
    fn send_event(&self, event: ElevatorEvent) { // No longer async
        if let Err(e) = self.event_tx.try_send(event) { // Use try_send
            error!("Elevator {} failed to send event: {}", self.id, e);
        }
    }
}
