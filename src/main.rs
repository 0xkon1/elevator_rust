use tokio::sync::mpsc;
use tokio::task;
use std::sync::{Arc, Mutex};
use log::info;

mod simulation;
mod web;

use simulation::controller::Controller;
use simulation::elevator::ElevatorEvent;
use simulation::types::{ElevatorRequest, PassengerId, Floor};
use simulation::controller::SimulationState;

#[tokio::main]
async fn main() {
    // Initialize logging with a default of "info" if RUST_LOG is not set
    if std::env::var("RUST_LOG").is_err() {
        unsafe {
            std::env::set_var("RUST_LOG", "info");
        }
    }
    env_logger::init();
    
    println!("Elevator simulation application started.");
    println!("Web server running at http://localhost:3000");
    info!("Starting elevator simulation.");

    // Create a shared state for the simulation accessible by the web server
    let simulation_state = Arc::new(Mutex::new(SimulationState::default()));

    // Channels for Controller <-> Elevator communication
    // One sender (all_elevators_event_tx) for all elevators to send events to the controller
    // One receiver (elevator_event_rx_for_controller) for the controller to receive all events
    let (all_elevators_event_tx, elevator_event_rx_for_controller) = mpsc::channel::<ElevatorEvent>(100);

    // Channels for external floor requests (e.g., from web interface or passenger generator)
    let (floor_request_tx, floor_request_rx) = mpsc::channel::<ElevatorRequest>(100);

    // Channel for new passenger requests (id, current_floor, destination_floor)
    let (new_passenger_tx, new_passenger_rx) = mpsc::channel::<(PassengerId, Floor, Floor)>(100);


    // Create and run the Controller
    let mut controller = Controller::new(
        all_elevators_event_tx.clone(), // Sender that will be cloned for each elevator
        Arc::clone(&simulation_state),
        floor_request_tx.clone(), // Clone for passenger generator
        new_passenger_rx, // Pass new_passenger_rx to Controller::new
    );
    
    controller.spawn_elevators().await;

    // Run the controller in a separate task
    let controller_handle = task::spawn(async move {
        // Pass the receivers into the run method
        controller.run(elevator_event_rx_for_controller, floor_request_rx, new_passenger_tx).await;
    });

    // Run the web server in a separate task
    let web_server_handle = task::spawn(async move {
        web::routes::start_server(Arc::clone(&simulation_state), floor_request_tx).await;
    });

    // Await both tasks to keep the main function alive
    let _ = tokio::join!(controller_handle, web_server_handle);
}
