use crate::{
    extraction::calls::type_inference::{find_invoked_type, infer_argument_type},
    parsing::calls::extract_invoked_object,
};
use models::{Assignment, AssignmentKey, CallStatement};
use std::collections::HashMap;

/// Evaluates invocations and determines on what type each function is called, if its declaration
/// did not tell.
pub fn evaluate_invocations<'a>(
    calls: impl IntoIterator<Item = &'a mut CallStatement>,
    assignments_map: &HashMap<AssignmentKey, Assignment>,
) {
    for call in calls {
        if call.invoked_on.is_none()
            && let Some(invoked_object) = extract_invoked_object(&call.function_name)
        {
            call.invoked_on = find_invoked_type(
                invoked_object,
                &call.enclosing_function_name,
                &call.enclosing_class_name,
                assignments_map,
            );
        }

        for arg in &mut call.arguments {
            infer_argument_type(
                arg,
                &call.enclosing_function_name,
                &call.enclosing_class_name,
                assignments_map,
            );
        }
    }
}
