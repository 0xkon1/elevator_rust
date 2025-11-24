// src/simulation/tests.rs
#![cfg(test)]

use super::{
    elevator::{Elevator, ElevatorCommand, ElevatorEvent},
    types::*,
};
use tokio::sync::mpsc;
use tokio::time::{timeout, Duration};

// Helper function to create a new elevator with channels
fn setup_elevator(
    id: ElevatorId,
) -> (
    Elevator,
    mpsc::Sender<ElevatorCommand>,
    mpsc::Receiver<ElevatorEvent>,
) {
    let (cmd_tx, cmd_rx) = mpsc::channel(10);
    let (event_tx, event_rx) = mpsc::channel(10);
    let elevator = Elevator::new(id, cmd_rx, event_tx);
    (elevator, cmd_tx, event_rx)
}

#[tokio::test]
async fn elevator_starts_at_floor_0_closed() {
    let (elevator, _cmd_tx, _event_rx) = setup_elevator(0);
    assert_eq!(elevator.status.current_floor, 0);
    assert_eq!(elevator.status.door_state, DoorState::Closed);
    assert_eq!(elevator.status.direction, Direction::None);
    assert_eq!(elevator.status.current_passengers.len(), 0);
}

#[tokio::test]
async fn elevator_open_and_close_doors() {
    let (mut elevator, cmd_tx, mut event_rx) = setup_elevator(0);
    let elevator_task = tokio::spawn(async move {
        elevator.run().await;
    });

    // Expect initial status update with closed doors
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closed),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Test opening doors
    cmd_tx.send(ElevatorCommand::OpenDoors).await.unwrap();

    // Expect StatusUpdate: Opening
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Opening),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Expect StatusUpdate: Open
    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap(); // Give it time to actually open
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Open),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Expect DoorsOpened event
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::DoorsOpened(_, _) => assert!(true),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Test closing doors
    cmd_tx.send(ElevatorCommand::CloseDoors).await.unwrap();

    // Expect StatusUpdate: Closing
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closing),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Expect StatusUpdate: Closed
    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap(); // Give it time to actually close
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closed),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Expect DoorsClosed event
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::DoorsClosed(_, _) => assert!(true),
        _ => panic!("Unexpected event: {:?}", event),
    }

    elevator_task.abort();
}

#[tokio::test]
async fn elevator_moves_to_floor() {
    let (mut elevator, cmd_tx, mut event_rx) = setup_elevator(0);
    let elevator_task = tokio::spawn(async move {
        elevator.run().await;
    });

    // Consume initial status update (default: Closed, Stopped at 0)
    eprintln!("Test: Waiting for initial status update...");
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await
        .expect("Test: Failed to receive initial status update or timed out")
        .expect("Test: Elevator event channel closed unexpectedly at start");
    eprintln!("Test: Received initial event: {:?}", event);
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.current_floor, 0, "Initial status update: unexpected current_floor"),
        _ => panic!("Test: Unexpected initial event: {:?}", event),
    }

    // Send command to move to floor 2
    eprintln!("Test: Sending GoToFloor(2) command...");
    cmd_tx.send(ElevatorCommand::GoToFloor(2)).await
        .expect("Test: Failed to send GoToFloor command to elevator");

    // Expect StatusUpdate: Moving (from 0 to 2, direction Up)
    eprintln!("Test: Waiting for moving status update with target_floor: Some(2)...");
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await
        .expect("Test: Failed to receive first moving status update or timed out")
        .expect("Test: Elevator event channel closed unexpectedly during move");
    eprintln!("Test: Received event during move (Floor 0 -> 1): {:?}", event);
    if let ElevatorEvent::StatusUpdate(_, status) = event {
        assert_eq!(status.state, ElevatorState::Moving);
        assert_eq!(status.direction, Direction::Up);
        assert_eq!(status.current_floor, 0); // Still at 0 at this point
        assert_eq!(status.target_floor, Some(2));
    } else {
        panic!("Test: Unexpected event during move start: {:?}", event);
    }

    // Expect StatusUpdate: Moving (at floor 1)
    eprintln!("Test: Waiting for moving status update at floor 1 (after 2s)...");
    let event = timeout(Duration::from_secs(3), event_rx.recv()).await // 2s for 1st floor + 1s buffer
        .expect("Test: Failed to receive moving status update at floor 1 or timed out")
        .expect("Test: Elevator event channel closed unexpectedly at floor 1");
    eprintln!("Test: Received event during move (Floor 1 -> 2): {:?}", event);
    if let ElevatorEvent::StatusUpdate(_, status) = event {
        assert_eq!(status.state, ElevatorState::Moving);
        assert_eq!(status.direction, Direction::Up);
        assert_eq!(status.current_floor, 1);
        assert_eq!(status.target_floor, Some(2));
    } else {
        panic!("Test: Unexpected event at floor 1: {:?}", event);
    }

    // Expect StatusUpdate: Stopped at floor 2
    eprintln!("Test: Waiting for stopped status update at floor 2 (after 4s total travel)...");
    let event = timeout(Duration::from_secs(3), event_rx.recv()).await // 2s for 2nd floor + 1s buffer
        .expect("Test: Failed to receive stopped status update at floor 2 or timed out")
        .expect("Test: Elevator event channel closed unexpectedly at floor 2");
    eprintln!("Test: Received event after move: {:?}", event);
    match event {
        ElevatorEvent::StatusUpdate(_, status) => {
            assert_eq!(status.state, ElevatorState::Stopped, "Status after arrival: unexpected state");
            assert_eq!(status.current_floor, 2, "Status after arrival: unexpected current_floor");
            assert_eq!(status.target_floor, None, "Status after arrival: unexpected target_floor");
            assert_eq!(status.direction, Direction::None, "Status after arrival: unexpected direction");
        }
        _ => panic!("Test: Unexpected event after arrival: {:?}", event),
    }

    // Expect ArrivedAtFloor event
    eprintln!("Test: Waiting for ArrivedAtFloor event...");
    let event = timeout(Duration::from_secs(2), event_rx.recv()).await
        .expect("Test: Failed to receive ArrivedAtFloor event or timed out")
        .expect("Test: Elevator event channel closed unexpectedly after arrival event");
    eprintln!("Test: Received ArrivedAtFloor event: {:?}", event);
    match event {
        ElevatorEvent::ArrivedAtFloor(_, floor) => assert_eq!(floor, 2, "ArrivedAtFloor event: unexpected floor"),
        _ => panic!("Test: Unexpected event: {:?}", event),
    }

    elevator_task.abort();
}

#[tokio::test]
async fn elevator_door_timeout() {
    let (mut elevator, cmd_tx, mut event_rx) = setup_elevator(0);
    let elevator_task = tokio::spawn(async move {
        elevator.run().await;
    });

    // Consume initial status update (default: Closed, Stopped at 0)
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closed),
        _ => panic!("Unexpected initial event: {:?}", event),
    }

    // Open doors
    cmd_tx.send(ElevatorCommand::OpenDoors).await.unwrap();

    // Consume StatusUpdate: Opening
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Opening),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Consume StatusUpdate: Open
    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Open),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Consume DoorsOpened event
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::DoorsOpened(_, _) => assert!(true),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Now wait for the 5-second timeout + 1s closing time.
    // The next events should be StatusUpdate: Closing, then StatusUpdate: Closed, then DoorsClosed
    // Give a generous timeout for the sequence to complete.
    // Elevator ticks every 100ms, door open timeout is 5s, door close simulation is 1s.
    // So expect closing events roughly after 5-6 seconds from DoorsOpened.
    let event = timeout(Duration::from_secs(6), event_rx.recv()).await.unwrap().unwrap(); // Wait for Closing
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closing),
        _ => panic!("Expected Closing StatusUpdate, got {:?}", event),
    }

    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap(); // Wait for Closed
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closed),
        _ => panic!("Expected Closed StatusUpdate, got {:?}", event),
    }

    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap(); // Wait for DoorsClosed
    match event {
        ElevatorEvent::DoorsClosed(_, _) => assert!(true),
        _ => panic!("Expected DoorsClosed event, got {:?}", event),
    }

    elevator_task.abort();
}

#[tokio::test]
async fn elevator_add_and_remove_passenger() {
    let (mut elevator, cmd_tx, mut event_rx) = setup_elevator(0);
    let elevator_task = tokio::spawn(async move {
        elevator.run().await;
    });

    // Consume initial status update
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closed),
        _ => panic!("Unexpected initial event: {:?}", event),
    }

    // Open doors first for passenger to enter
    cmd_tx.send(ElevatorCommand::OpenDoors).await.unwrap();

    // Consume StatusUpdate: Opening
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Opening),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Consume StatusUpdate: Open
    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Open),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Consume DoorsOpened event
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::DoorsOpened(_, _) => assert!(true),
        _ => panic!("Unexpected event: {:?}", event),
    }

    // Add passenger
    let passenger_id = 1;
    let destination_floor = 3;
    cmd_tx.send(ElevatorCommand::AddPassenger(passenger_id, destination_floor)).await.unwrap();

    // Expect PassengerEntered event
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::PassengerEntered(el_id, p_id) => {
            assert_eq!(el_id, 0);
            assert_eq!(p_id, passenger_id);
        }
        _ => panic!("Expected PassengerEntered event, got {:?}", event),
    }

    // Expect StatusUpdate with new passenger
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert!(status.current_passengers.contains(&passenger_id)),
        _ => panic!("Expected StatusUpdate with passenger, got {:?}", event),
    }

    // Close doors so elevator can move
    cmd_tx.send(ElevatorCommand::CloseDoors).await.unwrap();
    let _ = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap(); // StatusUpdate: Closing
    let _ = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap(); // StatusUpdate: Closed
    let _ = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap(); // DoorsClosed

    // Simulate moving to destination floor (floor 3)
    cmd_tx.send(ElevatorCommand::GoToFloor(destination_floor)).await.unwrap();

    // Expect StatusUpdate: Moving (from 0 to 1)
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.expect("Failed to receive moving status update (0->1) or timed out").expect("Channel closed for moving status update (0->1)");
    match event {
        ElevatorEvent::StatusUpdate(_, status) => {
            assert_eq!(status.state, ElevatorState::Moving);
            assert_eq!(status.current_floor, 0);
            assert_eq!(status.target_floor, Some(3));
            assert_eq!(status.direction, Direction::Up);
        }
        _ => panic!("Unexpected event for moving status (0->1): {:?}", event),
    }

    // Expect StatusUpdate: Moving (at floor 1)
    let event = timeout(Duration::from_secs(3), event_rx.recv()).await.expect("Failed to receive moving status update (at 1) or timed out").expect("Channel closed for moving status update (at 1)"); // 2s travel + 1s buffer
    match event {
        ElevatorEvent::StatusUpdate(_, status) => {
            assert_eq!(status.state, ElevatorState::Moving);
            assert_eq!(status.current_floor, 1);
            assert_eq!(status.target_floor, Some(3));
            assert_eq!(status.direction, Direction::Up);
        }
        _ => panic!("Unexpected event for moving status (at 1): {:?}", event),
    }

    // Expect StatusUpdate: Moving (at floor 2)
    let event = timeout(Duration::from_secs(3), event_rx.recv()).await.expect("Failed to receive moving status update (at 2) or timed out").expect("Channel closed for moving status update (at 2)"); // 2s travel + 1s buffer
    match event {
        ElevatorEvent::StatusUpdate(_, status) => {
            assert_eq!(status.state, ElevatorState::Moving);
            assert_eq!(status.current_floor, 2);
            assert_eq!(status.target_floor, Some(3));
            assert_eq!(status.direction, Direction::Up);
        }
        _ => panic!("Unexpected event for moving status (at 2): {:?}", event),
    }

    // Expect StatusUpdate: Stopped (at floor 3)
    let event = timeout(Duration::from_secs(3), event_rx.recv()).await.expect("Failed to receive stopped status update (at 3) or timed out").expect("Channel closed for stopped status update (at 3)"); // 2s travel + 1s buffer
    match event {
        ElevatorEvent::StatusUpdate(_, status) => {
            assert_eq!(status.state, ElevatorState::Stopped);
            assert_eq!(status.current_floor, 3);
            assert_eq!(status.target_floor, None);
            assert_eq!(status.direction, Direction::None);
        }
        _ => panic!("Unexpected event for stopped status (at 3): {:?}", event),
    }

    // Expect ArrivedAtFloor event
    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.expect("Failed to receive ArrivedAtFloor event or timed out").expect("Channel closed for ArrivedAtFloor event");
    match event {
        ElevatorEvent::ArrivedAtFloor(_, floor) => assert_eq!(floor, 3),
        _ => panic!("Unexpected event for ArrivedAtFloor: {:?}", event),
    }

    // Doors open automatically upon arrival
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.expect("Timeout waiting for StatusUpdate: Opening after arrival").expect("Channel closed for StatusUpdate: Opening after arrival"); // StatusUpdate: Opening
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Opening, "After arrival: Expected Opening"),
        _ => panic!("After arrival: Unexpected event: {:?}", event),
    }

    let event = timeout(Duration::from_secs(2), event_rx.recv()).await.expect("Timeout waiting for StatusUpdate: Open after arrival").expect("Channel closed for StatusUpdate: Open after arrival"); // StatusUpdate: Open
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Open, "After arrival: Expected Open"),
        _ => panic!("After arrival: Unexpected event: {:?}", event),
    }

    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.expect("Timeout waiting for DoorsOpened after arrival").expect("Channel closed for DoorsOpened after arrival"); // DoorsOpened
    match event {
        ElevatorEvent::DoorsOpened(_, _) => assert!(true, "After arrival: Expected DoorsOpened"),
        _ => panic!("After arrival: Unexpected event: {:?}", event),
    }

    // Remove passenger (simulating arrival at destination)
    cmd_tx.send(ElevatorCommand::RemovePassenger(passenger_id)).await.unwrap();

    // Expect PassengerExited event
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::PassengerExited(el_id, p_id) => {
            assert_eq!(el_id, 0);
            assert_eq!(p_id, passenger_id);
        }
        _ => panic!("Expected PassengerExited event, got {:?}", event),
    }

    // Expect StatusUpdate without passenger
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert!(!status.current_passengers.contains(&passenger_id)),
        _ => panic!("Expected StatusUpdate without passenger, got {:?}", event),
    }

    elevator_task.abort();
}

#[tokio::test]
async fn elevator_respects_max_passengers() {
    let (mut elevator, cmd_tx, mut event_rx) = setup_elevator(0);
    let elevator_task = tokio::spawn(async move {
        elevator.run().await;
    });

    // Consume initial status update
    let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    match event {
        ElevatorEvent::StatusUpdate(_, status) => assert_eq!(status.door_state, DoorState::Closed),
        _ => panic!("Unexpected initial event: {:?}", event),
    }

    // Open doors
    cmd_tx.send(ElevatorCommand::OpenDoors).await.unwrap();

    // Consume StatusUpdate: Opening, StatusUpdate: Open, DoorsOpened
    let _ = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
    let _ = timeout(Duration::from_secs(2), event_rx.recv()).await.unwrap().unwrap();
    let _ = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();

    // Add max passengers
    for i in 0..MAX_PASSENGERS_PER_ELEVATOR {
        let passenger_id = i as PassengerId;
        cmd_tx.send(ElevatorCommand::AddPassenger(passenger_id, 3)).await.unwrap();

        // Expect PassengerEntered event
        let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
        match event {
            ElevatorEvent::PassengerEntered(el_id, p_id) => {
                assert_eq!(el_id, 0);
                assert_eq!(p_id, passenger_id);
            }
            _ => panic!("Expected PassengerEntered event, got {:?}", event),
        }
        // Expect StatusUpdate with new passenger
        let event = timeout(Duration::from_secs(1), event_rx.recv()).await.unwrap().unwrap();
        match event {
            ElevatorEvent::StatusUpdate(_, status) => assert!(status.current_passengers.contains(&passenger_id)),
            _ => panic!("Expected StatusUpdate with passenger, got {:?}", event),
        }
    }

    // Try to add one more passenger
    let extra_passenger_id = MAX_PASSENGERS_PER_ELEVATOR as PassengerId;
    cmd_tx.send(ElevatorCommand::AddPassenger(extra_passenger_id, 3)).await.unwrap();

    // Verify that no PassengerEntered event or status update for the extra passenger occurs
    // We expect no new events related to this passenger, so `recv()` should time out.
    let result = timeout(Duration::from_secs(1), event_rx.recv()).await;
    assert!(result.is_err(), "No new event expected when adding passenger to full elevator.");

    // Verify elevator status still has only MAX_PASSENGERS_PER_ELEVATOR passengers
    // We can explicitly query the elevator's current status if needed,
    // or rely on the last StatusUpdate to confirm. For now, rely on previous StatusUpdates.
    // The previous StatusUpdate consumed should have MAX_PASSENGERS_PER_ELEVATOR.

    elevator_task.abort();
}

// Controller tests will come later.
