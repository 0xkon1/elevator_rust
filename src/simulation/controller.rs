use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::types::{Direction, Elevator, ElevatorState, SystemState};

/// The main logic for the central controller thread.
pub fn controller_thread(system_state: Arc<Mutex<SystemState>>) {
    loop {
        let mut state = system_state.lock().unwrap();
        
        // Avoid processing if there are no requests
        if state.floor_requests.is_empty() {
            // Unlock before sleeping to prevent holding the lock unnecessarily
            drop(state);
            thread::sleep(Duration::from_millis(100));
            continue;
        }

        // Take all current requests to process them.
        let requests = std::mem::take(&mut state.floor_requests);
        let mut unassigned_requests = Vec::new();

        for request in requests {
            let best_elevator = find_best_elevator(&state.elevators, request.floor, request.direction);

            if let Some(elevator_id) = best_elevator {
                let elevator = &mut state.elevators[elevator_id];
                // S2 & S3: Do not add requests that are out of bounds
                if (elevator.current_floor == 0 && request.direction == Direction::Down) || 
                   (elevator.current_floor == super::types::NUM_FLOORS - 1 && request.direction == Direction::Up) {
                    // This request is invalid for the current floor, ignore it.
                } else {
                    elevator.requests.insert(request.floor);
                    println!(
                        "Zentrale: Fahrauftrag für Ebene {} ({:?}) an Fahrstuhl {} vergeben.",
                        request.floor, request.direction, elevator_id
                    );
                }
            } else {
                unassigned_requests.push(request);
            }
        }

        // Put back any requests that couldn't be assigned.
        state.floor_requests.extend(unassigned_requests);

        // Unlock before sleeping
        drop(state);
        thread::sleep(Duration::from_millis(200));
    }
}

/// Finds the most suitable elevator for a given request.
fn find_best_elevator(elevators: &[Elevator], floor: u8, direction: Direction) -> Option<usize> {
    let mut best_candidate: Option<(usize, i32)> = None; // (id, score)

    for elevator in elevators {
        let score = calculate_score(elevator, floor, direction);
        if score < std::i32::MAX {
            if best_candidate.is_none() || score < best_candidate.unwrap().1 {
                best_candidate = Some((elevator.id, score));
            }
        }
    }
    best_candidate.map(|(id, _)| id)
}

/// Calculates a score for an elevator's suitability for a request.
/// Lower score is better. A score of i32::MAX means unsuitable.
fn calculate_score(elevator: &Elevator, floor: u8, direction: Direction) -> i32 {
    let distance = (elevator.current_floor as i32 - floor as i32).abs();

    match elevator.state {
        ElevatorState::Idle => {
            // Idle elevators are good candidates. Score is based on distance.
            100 + distance
        }
        ElevatorState::Moving => {
            if let Some(elevator_dir) = elevator.direction {
                if elevator_dir == direction {
                    // Moving towards the requested floor
                    let is_on_the_way = match elevator_dir {
                        Direction::Up => elevator.current_floor <= floor,
                        Direction::Down => elevator.current_floor >= floor,
                    };
                    if is_on_the_way {
                        // Best case: on the way. Score is distance.
                        distance
                    } else {
                        // It's moving in the right direction but passed the floor.
                        // It will have to come back. High score.
                        300 + distance
                    }
                } else {
                    // Moving in the opposite direction. Very high score.
                    500 + distance
                }
            } else {
                // Moving but no direction? Should not happen, but treat as unsuitable.
                std::i32::MAX
            }
        }
    }
}
