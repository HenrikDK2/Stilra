"""Verify frame and surface evidence from the real terminal interaction."""


def verify(desktop, result, frames):
    desktop.step("attribute terminal input and displayed surface generations")
    evidence = next(
        (row for row in result["evidence"]["accepted"] if row["file"] == "frames.evidence.json"),
        None,
    )
    assert evidence is not None, result["evidence"]
    assert evidence["coverage"]["input"] == result["coverage"]["frames"], evidence
    assert evidence["coverage"]["presentation"]["status"] == "unavailable", evidence
    response = result["attribution"]["input_response"]
    stages = response["stages"]
    end_to_end = stages["dispatch_to_present_ns"]
    assert end_to_end["samples"] > 0, response
    assert end_to_end["p50"] <= end_to_end["p99"] <= end_to_end["max"], end_to_end
    assert any(
        row["app_id"] and row["output"] and row["frame"] for row in end_to_end["outliers"]
    ), end_to_end

    surfaces = result["attribution"]["surface_generations"]["surfaces"]
    assert any(row["stages"]["wire"] and row["stages"]["applied"] for row in surfaces), surfaces
    assert any(row["stages"]["displayed"] for row in surfaces), surfaces
    assert any(row["presentation_basis"] == "headless-compose" for row in frames)
    assert all(row["kms_present_mode"] is None for row in frames)
    assert any(
        surface["surface_generation"] == surface["surface_id"]
        and surface["frame_id"] == row["frame"]
        for row in frames
        for surface in row["surfaces"]
    )
