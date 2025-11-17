use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use elevator_rust::simulation::controller::controller_thread;
use elevator_rust::simulation::elevator::elevator_thread;
use elevator_rust::simulation::passenger::passenger_spawner_thread;
use elevator_rust::simulation::types::{SystemState, NUM_ELEVATORS};

fn main() {
    let system_state = Arc::new(Mutex::new(SystemState::new()));
    let mut handles = vec![];

    println!("Fahrstuhlsimulation wird gestartet...");

    // Start Central Controller Thread
    let controller_state = Arc::clone(&system_state);
    handles.push(thread::spawn(move || {
        controller_thread(controller_state);
    }));

    // Start Elevator Threads
    for i in 0..NUM_ELEVATORS {
        let elevator_state = Arc::clone(&system_state);
        handles.push(thread::spawn(move || {
            elevator_thread(i, elevator_state);
        }));
    }

    // Start Passenger Spawner Thread
    let passenger_state = Arc::clone(&system_state);
    handles.push(thread::spawn(move || {
        passenger_spawner_thread(passenger_state);
    }));

    // Run simulation for a certain duration, e.g., 2 minutes
    thread::sleep(Duration::from_secs(120));
    println!("Fahrstuhlsimulation wird beendet.");

    // Note: In a real application, we would have a graceful shutdown mechanism.
    // For this simulation, we just exit, and the threads will be terminated.
}