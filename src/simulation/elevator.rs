use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use rand::Rng;

use super::types::{
    Direction, DoorState, ElevatorState, SystemState, DOOR_OPERATION_TIME,
    DOOR_OPEN_TIMEOUT, NUM_FLOORS, OBSTACLE_DETECTION_CHANCE, TRAVEL_TIME_PER_FLOOR,
    MAX_PASSENGERS_PER_ELEVATOR,
};

/// The main logic for an elevator cabin thread.
pub fn elevator_thread(id: usize, system_state: Arc<Mutex<SystemState>>) {
    loop {
        thread::sleep(Duration::from_millis(50));
        let mut state = system_state.lock().unwrap();
        let elevator = &mut state.elevators[id];

        // F4: Display current position (state)
        // This would be a print statement, but to avoid spamming, we'll print on state changes.

        match elevator.state {
            ElevatorState::Idle => handle_idle_state(elevator),
            ElevatorState::Moving => handle_moving_state(elevator),
        }
        
        // Handle door state machine regardless of elevator state
        handle_door_state(elevator);
    }
}

fn handle_idle_state(elevator: &mut super::types::Elevator) {
    // If doors are closed and there are requests, start moving.
    if elevator.door_state == DoorState::Closed && !elevator.requests.is_empty() {
        // Determine next direction based on requests
        let next_target = elevator.requests.iter().next().cloned();
        if let Some(target) = next_target {
            let current_floor = elevator.current_floor;
            if target > current_floor {
                elevator.direction = Some(Direction::Up);
                elevator.state = ElevatorState::Moving;
            } else if target < current_floor {
                elevator.direction = Some(Direction::Down);
                elevator.state = ElevatorState::Moving;
            } else {
                // Request for the current floor, just open doors
                elevator.requests.remove(&target);
                elevator.door_state = DoorState::Opening;
                elevator.door_timer = Instant::now();
                println!("Fahrstuhl {}: Türen öffnen sich auf Ebene {}.", elevator.id, elevator.current_floor);
            }
        } else {
            elevator.direction = None;
        }
    }
}

fn handle_moving_state(elevator: &mut super::types::Elevator) {
    // S1: Doors must be closed to move
    if elevator.door_state != DoorState::Closed {
        return;
    }

    // Simulate travel time
    thread::sleep(Duration::from_millis(TRAVEL_TIME_PER_FLOOR));

    let direction = elevator.direction.unwrap(); // Should always have a direction when moving
    let new_floor = match direction {
        Direction::Up => elevator.current_floor + 1,
        Direction::Down => elevator.current_floor - 1,
    };
    elevator.current_floor = new_floor;
    println!("Fahrstuhl {}: Fährt... Aktuelle Ebene {}", elevator.id, elevator.current_floor);

    // Z1: Check if we have arrived at a requested floor
    if elevator.requests.contains(&new_floor) {
        elevator.state = ElevatorState::Idle; // Stop at the floor
        elevator.requests.remove(&new_floor);
        
        // If no more requests in the current direction, set direction to None
        let has_more_in_dir = elevator.requests.iter().any(|&r| {
            (direction == Direction::Up && r > new_floor) || (direction == Direction::Down && r < new_floor)
        });
        if !has_more_in_dir {
            elevator.direction = None;
        }

        // Z1: Announce arrival and open doors
        println!("Fahrstuhl {}: Ankunft auf Ebene {}. Türen öffnen sich.", elevator.id, new_floor);
        elevator.door_state = DoorState::Opening;
        elevator.door_timer = Instant::now();
    }

    // S2 & S3: Boundary checks
    if (new_floor == 0 && direction == Direction::Down) || (new_floor == NUM_FLOORS - 1 && direction == Direction::Up) {
        elevator.state = ElevatorState::Idle;
        elevator.direction = None;
    }
}

fn handle_door_state(elevator: &mut super::types::Elevator) {
    let now = Instant::now();
    match elevator.door_state {
        DoorState::Opening => {
            if now.duration_since(elevator.door_timer).as_millis() as u64 >= DOOR_OPERATION_TIME {
                elevator.door_state = DoorState::Open;
                elevator.door_timer = Instant::now(); // Start timeout timer
                println!("Fahrstuhl {}: Türen sind offen auf Ebene {}.", elevator.id, elevator.current_floor);
                
                // P4: Passengers exit
                let mut arrived_passengers = 0;
                elevator.passengers.retain(|p| {
                    if p.destination == elevator.current_floor {
                        println!("Passagier {} verlässt Fahrstuhl {} auf Ebene {}.", p.id, elevator.id, elevator.current_floor);
                        arrived_passengers += 1;
                        false
                    } else {
                        true
                    }
                });
            }
        }
        DoorState::Open => {
            // S6: Check for overweight
            if elevator.passengers.len() > MAX_PASSENGERS_PER_ELEVATOR {
                println!("Fahrstuhl {}: Überladen! {} Passagiere (max {}). Türen bleiben offen.", 
                         elevator.id, elevator.passengers.len(), MAX_PASSENGERS_PER_ELEVATOR);
                elevator.door_timer = Instant::now(); // Reset timeout
                return;
            }
            
            // S4: Close doors after timeout
            if now.duration_since(elevator.door_timer).as_millis() as u64 >= DOOR_OPEN_TIMEOUT {
                elevator.door_state = DoorState::Closing;
                elevator.door_timer = Instant::now();
                println!("Fahrstuhl {}: Türen schließen sich auf Ebene {}.", elevator.id, elevator.current_floor);
            }
        }
        DoorState::Closing => {
            // S7: Obstacle detection
            if rand::thread_rng().gen_bool(OBSTACLE_DETECTION_CHANCE) {
                elevator.door_state = DoorState::Opening;
                elevator.door_timer = Instant::now();
                println!("Fahrstuhl {}: Hindernis erkannt! Türen öffnen sich wieder.", elevator.id);
                return;
            }

            if now.duration_since(elevator.door_timer).as_millis() as u64 >= DOOR_OPERATION_TIME {
                elevator.door_state = DoorState::Closed;
                println!("Fahrstuhl {}: Türen sind geschlossen auf Ebene {}.", elevator.id, elevator.current_floor);
            }
        }
        DoorState::Closed => {
            // Do nothing
        }
    }
}
