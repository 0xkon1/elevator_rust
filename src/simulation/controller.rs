//! Defines the central Controller component for the elevator simulation.
//!
//! The Controller is responsible for orchestrating the entire simulation,
//! managing elevator and passenger states, processing requests, and enforcing
//! simulation rules.

use std::collections::{HashMap, VecDeque};
use tokio::sync::mpsc;
use tokio::time::{sleep, Duration};
use log::{info, warn, error, debug};
use rand::Rng;
use rand::seq::SliceRandom;
use rand::rngs::StdRng; // Added
use rand::SeedableRng; // Added
use std::sync::{Arc, Mutex};
use serde::Serialize; // Added this line

use crate::simulation::elevator::{Elevator, ElevatorCommand, ElevatorEvent};
use crate::simulation::types::{
    ElevatorId, Floor, PassengerId, Direction, DoorState, ElevatorRequest,
    ElevatorStatus, PassengerStatus, Passenger, PassengerState,
    NUM_ELEVATORS, NUM_FLOORS, MAX_PASSENGERS_PER_ELEVATOR, ElevatorState, // Added ElevatorState
};

/// Represents the overall state of the simulation that can be exposed to a web interface.
/// This will be protected by an Arc<Mutex> for concurrent access.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SimulationState {
    pub elevator_statuses: HashMap<ElevatorId, ElevatorStatus>,
    pub passenger_statuses: HashMap<PassengerId, PassengerStatus>,
    pub floor_requests_up: VecDeque<Floor>, // Requests for UP from a floor
    pub floor_requests_down: VecDeque<Floor>, // Requests for DOWN from a floor
}

pub struct Controller {
    // Senders for commands to each elevator
    elevator_command_txs: HashMap<ElevatorId, mpsc::Sender<ElevatorCommand>>,
    // Sender for events to all elevators (cloned and passed to each Elevator)
    all_elevators_event_tx: mpsc::Sender<ElevatorEvent>,
    // All active passengers in the simulation
    passengers: HashMap<PassengerId, Passenger>,
    // Current simulation state, shared with external modules (e.g., web server)
    simulation_state: Arc<Mutex<SimulationState>>,
    // Channels for floor requests from the outside world
    floor_request_tx: mpsc::Sender<ElevatorRequest>,
    // Receiver for new passenger requests from passenger_generator_task
    new_passenger_rx: mpsc::Receiver<(PassengerId, Floor, Floor)>,
}

impl Controller {
    pub fn new(
        all_elevators_event_tx: mpsc::Sender<ElevatorEvent>,
        simulation_state: Arc<Mutex<SimulationState>>,
        floor_request_tx: mpsc::Sender<ElevatorRequest>,
        new_passenger_rx: mpsc::Receiver<(PassengerId, Floor, Floor)>,
    ) -> Self {
        Controller {
            elevator_command_txs: HashMap::new(),
            all_elevators_event_tx,
            passengers: HashMap::new(),
            simulation_state,
            floor_request_tx,
            new_passenger_rx,
        }
    }

    /// Spawns all elevator tasks and sets up their communication channels.
    pub async fn spawn_elevators(&mut self) {
        for i in 0..NUM_ELEVATORS {
            let elevator_id = i as ElevatorId;
            let (cmd_tx, cmd_rx) = mpsc::channel(100);
            let event_tx_for_elevator = self.all_elevators_event_tx.clone(); // Clone the sender for each elevator

            let mut elevator = Elevator::new(elevator_id, cmd_rx, event_tx_for_elevator);
            tokio::spawn(async move {
                elevator.run().await;
            });
            self.elevator_command_txs.insert(elevator_id, cmd_tx);
        }
        info!("Spawned {} elevators.", NUM_ELEVATORS);
    }

    pub async fn run(&mut self, mut elevator_event_rx: mpsc::Receiver<ElevatorEvent>, mut floor_request_rx: mpsc::Receiver<ElevatorRequest>, new_passenger_tx_from_main: mpsc::Sender<(PassengerId, Floor, Floor)>) {
        info!("Controller started.");

        // Spawn a task for passenger generation
        let floor_request_tx_clone = self.floor_request_tx.clone();
        tokio::spawn(async move {
            Self::passenger_generator_task(floor_request_tx_clone, new_passenger_tx_from_main).await; // Pass new_passenger_tx_from_main
        });

        loop {
            tokio::select! {
                // Handle events coming from elevators
                event = elevator_event_rx.recv() => {
                    if let Some(evt) = event {
                        self.handle_elevator_event(evt).await;
                    } else {
                        // All elevator event senders disconnected
                        error!("All elevator event senders disconnected. Controller shutting down.");
                        break;
                    }
                }
                // Handle new floor requests
                request = floor_request_rx.recv() => {
                    if let Some(req) = request {
                        self.handle_floor_request(req).await;
                    }
                }
                // Handle new passenger requests (id, current_floor, destination_floor)
                new_passenger_data = self.new_passenger_rx.recv() => {
                    if let Some((id, current_floor, destination_floor)) = new_passenger_data {
                        self.handle_new_passenger_request(id, current_floor, destination_floor).await;
                    }
                }
                _ = sleep(Duration::from_millis(500)) => {
                    // Periodic tick for controller logic (e.g., dispatching, passenger movement)
                    self.tick().await;
                }
            }
        }
    }

    async fn handle_elevator_event(&mut self, event: ElevatorEvent) {
        debug!("Controller received elevator event: {:?}", event);

        // Variables to store commands/calls to be executed after releasing the lock
        let mut commands_to_send: Vec<(ElevatorId, ElevatorCommand)> = Vec::new();
        let mut process_passengers_call: Option<(ElevatorId, Floor)> = None;
        let mut dispatch_call: Option<ElevatorId> = None;

        { // Block to limit the scope of `sim_state` lock
            let mut sim_state = self.simulation_state.lock().unwrap();

            match event.clone() { // Clone the event to use outside the locked scope if needed
                ElevatorEvent::StatusUpdate(id, status) => {
                    sim_state.elevator_statuses.insert(id, status.clone());
                    // Update passenger statuses if they are inside this elevator
                    for passenger_id in status.current_passengers.iter() {
                        if let Some(passenger) = self.passengers.get_mut(passenger_id) {
                            let passenger_status = sim_state.passenger_statuses.entry(*passenger_id).or_default();
                            passenger_status.current_floor = status.current_floor;
                            passenger.current_floor = status.current_floor;
                            // Update passenger state if elevator is holding and doors are open
                            if status.door_state == DoorState::Open && status.state == ElevatorState::Holding {
                                if let PassengerState::InElevator { id: el_id, destination_floor } = &passenger.state {
                                    if *el_id == id && status.current_floor == *destination_floor {
                                        passenger.state = PassengerState::ExitingElevator;
                                        passenger_status.state = PassengerState::ExitingElevator;
                                        info!("Passenger {} is exiting elevator {}", passenger_id, id);
                                        commands_to_send.push((id, ElevatorCommand::RemovePassenger(*passenger_id)));
                                    }
                                }
                            }
                        }
                    }
                }
                ElevatorEvent::ArrivedAtFloor(id, floor) => {
                    info!("Elevator {} arrived at floor {}", id, floor);
                    commands_to_send.push((id, ElevatorCommand::OpenDoors));
                }
                ElevatorEvent::DoorsOpened(id, floor) => {
                    info!("Elevator {} doors opened at floor {}", id, floor);
                    process_passengers_call = Some((id, floor));
                }
                ElevatorEvent::DoorsClosed(id, _floor) => {
                    info!("Elevator {} doors closed at floor {}", id, _floor);
                    dispatch_call = Some(id);
                }
                ElevatorEvent::PassengerEntered(el_id, passenger_id) => {
                    info!("Controller: Passenger {} entered elevator {}", passenger_id, el_id);
                    if let Some(passenger) = self.passengers.get_mut(&passenger_id) {
                        passenger.state = PassengerState::InElevator {
                            id: el_id,
                            destination_floor: passenger.destination_floor,
                        };
                        let passenger_status = sim_state.passenger_statuses.entry(passenger_id).or_default();
                        passenger_status.state = passenger.state.clone();
                    }
                }
                ElevatorEvent::PassengerExited(el_id, passenger_id) => {
                    info!("Controller: Passenger {} exited elevator {}", passenger_id, el_id);
                    if let Some(passenger) = self.passengers.get_mut(&passenger_id) {
                        // Update passenger state to Arrived
                        passenger.state = PassengerState::Arrived;
                        let passenger_status = sim_state.passenger_statuses.entry(passenger_id).or_default();
                        passenger_status.state = PassengerState::Arrived;
                        // Remove passenger from controller's active list
                        self.passengers.remove(&passenger_id);
                        sim_state.passenger_statuses.remove(&passenger_id);
                    }
                }
            }
        } // `sim_state` lock is released here

        // Execute commands/calls after the lock is released
        for (id, command) in commands_to_send {
            if let Some(tx) = self.elevator_command_txs.get(&id) {
                if let Err(e) = tx.send(command).await {
                    error!("Failed to send command to elevator {}: {}", id, e);
                }
            }
        }

        if let Some((id, floor)) = process_passengers_call {
            self.process_passengers_at_floor(id, floor).await;
        }
        if let Some(id) = dispatch_call {
            self.dispatch_elevator(id).await;
        }

        self.update_shared_state().await;
    }

    async fn handle_floor_request(&mut self, request: ElevatorRequest) {
        info!("Controller received floor request: {:?}", request);
        { // New block to limit the scope of `sim_state` lock
            let mut sim_state = self.simulation_state.lock().unwrap();
            match request {
                ElevatorRequest::FloorCall { floor, direction } => {
                    // Add to appropriate queue
                    match direction {
                        Direction::Up => sim_state.floor_requests_up.push_back(floor),
                        Direction::Down => sim_state.floor_requests_down.push_back(floor),
                        _ => warn!("Received floor call with no direction: {:?}", request),
                    }
                }
                ElevatorRequest::CabinCall { floor: _ } => { // Use _ to ignore the floor value as it's not used
                    warn!("Controller received unexpected CabinCall. Should be handled by elevator directly.");
                }
            }
        } // `sim_state` lock is released here
        // Immediately try to dispatch an elevator if possible
        self.assign_request_to_elevator().await;
    }

    async fn tick(&mut self) {
        // Send a tick command to all elevators for their internal logic (e.g., door timeouts)
        for tx in self.elevator_command_txs.values() {
            if let Err(e) = tx.send(ElevatorCommand::Tick).await {
                error!("Failed to send tick command to elevator: {}", e);
            }
        }
        // Further controller-specific periodic logic can go here
        self.assign_request_to_elevator().await; // Continuously try to assign requests
    }

    // Assigns pending floor requests to the "best" available elevator.
    // This is a simplified dispatching algorithm.
    async fn assign_request_to_elevator(&mut self) {
        let elevator_id_to_dispatch: Option<ElevatorId>;
        let request_floor_to_dispatch: Option<Floor>;

        { // Block to limit the scope of `sim_state` lock
            let mut sim_state = self.simulation_state.lock().unwrap();
            if sim_state.floor_requests_up.is_empty() && sim_state.floor_requests_down.is_empty() {
                return; // No pending requests
            }

            let mut available_elevators: Vec<ElevatorId> = Vec::new();
            for (id, status) in sim_state.elevator_statuses.iter() {
                // An elevator is "available" if it's not moving and its doors are closed
                if status.state == ElevatorState::Stopped && status.door_state == DoorState::Closed {
                    available_elevators.push(*id);
                }
            }

            // Simple strategy: assign to the first available elevator.
            // More sophisticated algorithms would consider direction, distance, etc.
            elevator_id_to_dispatch = available_elevators.pop();
            request_floor_to_dispatch = {
                if !sim_state.floor_requests_up.is_empty() {
                    sim_state.floor_requests_up.pop_front()
                } else if !sim_state.floor_requests_down.is_empty() {
                    sim_state.floor_requests_down.pop_front()
                } else {
                    None
                }
            };
        } // `sim_state` lock is released here

        if let Some(e_id) = elevator_id_to_dispatch {
            if let Some(floor) = request_floor_to_dispatch {
                info!("Assigning request for floor {} to elevator {}", floor, e_id);
                if let Some(tx) = self.elevator_command_txs.get(&e_id) {
                    if let Err(e) = tx.send(ElevatorCommand::GoToFloor(floor)).await {
                        error!("Failed to send GoToFloor command to elevator {}: {}", e_id, e);
                    }
                }
            }
        }
    }


    /// Handles passengers at a specific floor when elevator doors are open.
    async fn process_passengers_at_floor(&mut self, elevator_id: ElevatorId, current_floor: Floor) {
        let mut commands_to_send: Vec<(ElevatorId, ElevatorCommand)> = Vec::new();

        { // Block to limit the scope of `sim_state` lock
            let mut sim_state = self.simulation_state.lock().unwrap();
            let elevator_status = sim_state.elevator_statuses.get(&elevator_id).cloned();

            if let Some(el_status) = elevator_status {
                // Passengers exiting (P4)
                let passengers_to_exit: Vec<PassengerId> = self.passengers.iter()
                    .filter(|(_, p)| {
                        matches!(p.state, PassengerState::InElevator { id, destination_floor } if id == elevator_id && destination_floor == current_floor)
                    })
                    .map(|(id, _)| *id)
                    .collect();

                for passenger_id in passengers_to_exit {
                    commands_to_send.push((elevator_id, ElevatorCommand::RemovePassenger(passenger_id)));
                }

            // Passengers entering (P2, S5, S6)
            let mut rng = StdRng::from_entropy(); // Corrected: use StdRng
            let mut waiting_passengers_on_floor: Vec<(PassengerId, &mut Passenger)> = self.passengers.iter_mut()
                    .filter(|(_, p)| {
                        matches!(p.state, PassengerState::Idle { current_floor: cf, .. } if cf == current_floor)
                    })
                    .map(|(id, p)| (*id, p))
                    .collect();

                // Try to board passengers up to MAX_PASSENGERS_PER_ELEVATOR
                waiting_passengers_on_floor.shuffle(&mut rng); // Randomize who gets to enter first

                for (passenger_id, passenger) in waiting_passengers_on_floor {
                    if el_status.current_passengers.len() < MAX_PASSENGERS_PER_ELEVATOR {
                        commands_to_send.push((elevator_id, ElevatorCommand::AddPassenger(passenger_id, passenger.destination_floor)));
                        passenger.assigned_elevator_id = Some(elevator_id);
                        passenger.state = PassengerState::EnteringElevator { id: elevator_id };
                        let passenger_status = sim_state.passenger_statuses.entry(passenger_id).or_default();
                        passenger_status.assigned_elevator_id = Some(elevator_id);
                        passenger_status.state = passenger.state.clone();
                    } else {
                        info!("Elevator {} is full, passenger {} cannot enter.", elevator_id, passenger_id);
                        break; // Elevator is full
                    }
                }
            }
        } // `sim_state` lock is released here

        // Send commands after the lock is released
        for (id, command) in commands_to_send {
            if let Some(tx) = self.elevator_command_txs.get(&id) {
                if let Err(e) = tx.send(command).await {
                    error!("Failed to send command to elevator {}: {}", id, e);
                }
            }
        }
    }

    /// Generates new passengers at random intervals and floors. (P1)
    async fn passenger_generator_task(floor_request_tx: mpsc::Sender<ElevatorRequest>, new_passenger_tx: mpsc::Sender<(PassengerId, Floor, Floor)>) {
        let mut rng = StdRng::from_entropy(); // Seed once at the start of the task
        let mut passenger_id_counter = 0; // Local counter for generating IDs in this task
        
        // Generate first passenger immediately for visibility
        info!("Generating initial passenger immediately...");
        
        loop {
            // Logic to create a passenger
            let current_floor = rng.gen_range(0..NUM_FLOORS);
            let mut destination_floor = rng.gen_range(0..NUM_FLOORS);
            while destination_floor == current_floor {
                destination_floor = rng.gen_range(0..NUM_FLOORS); // Ensure different destination
            }

            let direction = if destination_floor > current_floor {
                Direction::Up
            } else {
                Direction::Down
            };

            // Send new passenger info to controller
            if let Err(e) = new_passenger_tx.send((passenger_id_counter, current_floor, destination_floor)).await {
                error!("Failed to send new passenger request to controller: {}", e);
            }

            info!("Generated new passenger request {} at floor {} for destination {}", passenger_id_counter, current_floor, destination_floor);

            // Send a floor call request (P1, F3.1)
            if let Err(e) = floor_request_tx.send(ElevatorRequest::FloorCall { floor: current_floor, direction }).await {
                error!("Failed to send floor call request for new passenger: {}", e);
            }
            passenger_id_counter += 1;

            // Wait for the next passenger
            sleep(Duration::from_secs(rng.gen_range(5..=15))).await; // New passenger every 5-15 seconds
        }
    }

    async fn update_shared_state(&self) {
        let mut sim_state = self.simulation_state.lock().unwrap();
        // Update all passenger statuses based on internal passenger data
        for (id, passenger) in &self.passengers {
            let passenger_status = sim_state.passenger_statuses.entry(*id).or_insert_with(|| PassengerStatus {
                id: *id,
                current_floor: passenger.current_floor,
                destination_floor: passenger.destination_floor,
                state: passenger.state.clone(),
                assigned_elevator_id: passenger.assigned_elevator_id,
            });
            passenger_status.current_floor = passenger.current_floor;
            passenger_status.state = passenger.state.clone();
            passenger_status.assigned_elevator_id = passenger.assigned_elevator_id;
        }
        // Remove arrived passengers from shared state (they are already removed from self.passengers)
        sim_state.passenger_statuses.retain(|id, _| self.passengers.contains_key(id));
    }

    async fn handle_new_passenger_request(&mut self, id: PassengerId, current_floor: Floor, destination_floor: Floor) {
        let passenger = Passenger::new(id, current_floor, destination_floor);
        info!("Controller: New passenger {} generated at floor {} for destination {}", id, current_floor, destination_floor);
        self.passengers.insert(id, passenger.clone());

        // Update shared state for web UI
        self.update_shared_state().await;

        // Optionally, immediately try to assign an elevator for this new floor request
        self.assign_request_to_elevator().await;
    }

    /// Dispatches an elevator to its next task based on current requests and its internal state.
    #[allow(unused_assignments)]
    async fn dispatch_elevator(&mut self, elevator_id: ElevatorId) {
        let mut target_floor: Option<Floor> = None;
        let mut elevator_status_for_dispatch: Option<ElevatorStatus> = None; // Store relevant status for decision making

        { // Block to limit the scope of `sim_state` lock
            let mut sim_state = self.simulation_state.lock().unwrap();
            elevator_status_for_dispatch = sim_state.elevator_statuses.get(&elevator_id).cloned();

            if let Some(el_status) = &elevator_status_for_dispatch {
                // Check for cabin calls first
                if !el_status.cabin_calls.is_empty() {
                    let current_floor = el_status.current_floor;
                    let next_floor_in_direction = match el_status.direction {
                        Direction::Up => el_status.cabin_calls.iter().find(|&&f| f > current_floor),
                        Direction::Down => el_status.cabin_calls.iter().rev().find(|&&f| f < current_floor),
                        Direction::None => el_status.cabin_calls.iter().next(), // Just pick any
                    };

                    if let Some(&floor) = next_floor_in_direction {
                        target_floor = Some(floor);
                    }
                }

                // If no cabin calls, check for floor requests from the controller's queues
                if target_floor.is_none() {
                    if !sim_state.floor_requests_up.is_empty() {
                        target_floor = sim_state.floor_requests_up.pop_front();
                    } else if !sim_state.floor_requests_down.is_empty() {
                        target_floor = sim_state.floor_requests_down.pop_front();
                    }
                }
            }
        } // `sim_state` lock is released here

        if let Some(floor) = target_floor {
            info!("Elevator {} dispatching to floor {}", elevator_id, floor);
            if let Some(tx) = self.elevator_command_txs.get(&elevator_id) {
                if let Err(e) = tx.send(ElevatorCommand::GoToFloor(floor)).await {
                    error!("Failed to send GoToFloor command to elevator {}: {}", elevator_id, e);
                }
            }
        } else {
            info!("Elevator {} has no immediate tasks. Remaining at floor {}.",
                  elevator_id,
                  elevator_status_for_dispatch.map_or(0, |s| s.current_floor));
        }
    }
}