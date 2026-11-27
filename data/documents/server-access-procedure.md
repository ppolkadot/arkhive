---
{"id":"server-access-procedure","title":"Server Access Procedure","department":"IT","tags":["server access","identity","maintenance"],"access":"internal","updated":"2026-11-20"}
---

## Request access

Virelume Fieldworks grants production server access for a defined job and time window. Open a service desk ticket before the maintenance window. Include the system name, the change or incident reference, the work you will perform, and the time you expect to finish. Ask the system owner to approve the scope in the ticket.

For work across multiple host groups, list each group in the request. The duty technician checks the approval for each group before issuing the session link.

| Role | Responsibility |
| --- | --- |
| Requester | Describe the task and report when work ends |
| System owner | Approve the host group and work window |
| IT duty technician | Issue access and verify that it expires |

## Start the session

1. Connect from a managed Virelume Fieldworks workstation. Confirm that it has checked in with device management.
2. Open the session link issued in the approved ticket. Sign in with your assigned account and complete the second factor prompt.
3. Check the account and system name before running any maintenance command. If either differs from the ticket, end the session and contact the duty technician.

These commands display the active account and host on a Windows session.

```powershell
whoami
hostname
```

## Close the request

End the session when work is complete. Add the start and end times, the change reference, and the verification outcome to the ticket. Record skipped actions and identify the next owner for any work that remains. The duty technician confirms that the grant expired and closes the request after the system owner acknowledges the result.

For an urgent incident, the duty lead can approve a shorter window in the incident ticket. Record the approval before opening a session. When a task needs more time, ask the system owner to extend it and wait for the new window before reconnecting.
