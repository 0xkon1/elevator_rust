use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use rand::Rng;

use super::types::{
    Direction, DoorState, FloorRequest, Passenger, SystemState, NUM_FLOORS,
    MAX_PASSENGERS_PER_ELEVATOR,
};

/// Spawns passenger threads at random intervals.
pub fn passenger_spawner_thread(system_state: Arc<Mutex<SystemState>>) {
    let mut passenger_id_counter: u32 = 0;
    loop {
        // Wait for a random time before spawning a new passenger
        let sleep_time = rand::thread_rng().gen_range(5000..15000);
        thread::sleep(Duration::from_millis(sleep_time));

        let state_clone = Arc::clone(&system_state);
        let passenger_id = passenger_id_counter;
        
        // P1: Passengers are created and choose a random direction
        thread::spawn(move || {
            passenger_thread(passenger_id, state_clone);
        });

        passenger_id_counter += 1;
    }
}

/// The main logic for a passenger thread.
fn passenger_thread(id: u32, system_state: Arc<Mutex<SystemState>>) {
    let (origin, destination, direction) = generate_trip();
    let passenger = Passenger { id, origin, destination };

    println!(
        "Passagier {} erscheint auf Ebene {} und will nach {}.",
        id, origin, destination
    );

    // Z3: idle on floor -> request elevator
    request_elevator(Arc::clone(&system_state), origin, direction);

    // Z3: enter cabin
    let boarded_elevator_id = board_elevator(Arc::clone(&system_state), &passenger);
    
    // Z3: choose destination
    if let Some(elevator_id) = boarded_elevator_id {
        println!(
            "Passagier {} betritt Fahrstuhl {} und wählt Ebene {}.",
            id, elevator_id, destination
        );
        // The passenger logic handles adding the destination to the elevator's requests upon boarding.

        // Z3: is in cabin -> wait for arrival
        wait_for_arrival(Arc::clone(&system_state), id, elevator_id);
        // The passenger thread terminates after arrival.
    }
    // If boarded_elevator_id is None, the passenger gives up (for this simulation).
}

/// Generates a random trip for a passenger.
fn generate_trip() -> (u8, u8, Direction) {
    let mut rng = rand::thread_rng();
    let origin = rng.gen_range(0..NUM_FLOORS);
    let mut destination = rng.gen_range(0..NUM_FLOORS);
    while origin == destination {
        destination = rng.gen_range(0..NUM_FLOORS);
    }
    let direction = if destination > origin { Direction::Up } else { Direction::Down };
    (origin, destination, direction)
}

/// Adds a floor request to the system state.
fn request_elevator(system_state: Arc<Mutex<SystemState>>, floor: u8, direction: Direction) {
    let mut state = system_state.lock().unwrap();
    let request = FloorRequest { floor, direction };
    // Avoid duplicate requests
    if !state.floor_requests.contains(&request) {
        state.floor_requests.push(request);
        println!(
            "Fahrauftrag: Ebene {}, Richtung {:?}.",
            floor, direction
        );
    }
}

/// Waits for a suitable elevator and boards it.
fn board_elevator(system_state: Arc<Mutex<SystemState>>, passenger: &Passenger) -> Option<usize> {
    loop {
        thread::sleep(Duration::from_millis(200));
        let mut state = system_state.lock().unwrap();
        
        for elevator in &mut state.elevators {
            // P2: Passengers enter when doors are open, opening, or closing
            let is_door_accessible = matches!(elevator.door_state, DoorState::Open | DoorState::Opening);

            if elevator.current_floor == passenger.origin && is_door_accessible {
                // Check if elevator is going in the right direction or is idle and can take them
                let correct_direction = match elevator.direction {
                    Some(dir) => dir == if passenger.destination > passenger.origin { Direction::Up } else { Direction::Down },
                    None => true, // Idle elevators can go any direction
                };

                // S5 & S6: Check passenger count
                if correct_direction && elevator.passengers.len() < MAX_PASSENGERS_PER_ELEVATOR {
                    // Board the elevator
                    elevator.passengers.push(passenger.clone());
                    // P3: Passenger chooses destination
                    elevator.requests.insert(passenger.destination);
                    return Some(elevator.id);
                }
            }
        }
    }
}

/// Waits until the passenger is no longer in the elevator, which means they have arrived.
fn wait_for_arrival(system_state: Arc<Mutex<SystemState>>, passenger_id: u32, elevator_id: usize) {
    loop {
        thread::sleep(Duration::from_millis(500));
        let state = system_state.lock().unwrap();
        let elevator = &state.elevators[elevator_id];

        // Check if the passenger is still on board.
        // The elevator thread is responsible for removing the passenger.
        if !elevator.passengers.iter().any(|p| p.id == passenger_id) {
            // Z3: Passenger has left the cabin
            println!("Passagier {} ist am Ziel angekommen und hat die Simulation verlassen.", passenger_id);
            return;
        }
    }
}
