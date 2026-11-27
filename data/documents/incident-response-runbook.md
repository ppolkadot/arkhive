---
{"id":"incident-response-runbook","title":"Security Incident Response Runbook","department":"Security","tags":["incident response","triage","security"],"access":"internal","updated":"2026-11-13"}
---

## Open the incident record

Anyone at Virelume Fieldworks can report suspicious account activity, lost devices, or unexpected system changes. Open a restricted incident ticket using the service desk. If you cannot reach the desk, contact the Security duty lead in the company directory. Include what happened, when you first noticed it, and which workstation, account, or work order was involved.

The duty lead assigns an incident owner. The owner records assumptions, confirmed facts, and decisions in separate fields so the next responder can pick up the work.

If shifts change during the response, the outgoing lead gives the incoming lead the incident reference, the last confirmed status, and the time of the next scheduled update.

## Triage and contain

| Observation | First action |
| --- | --- |
| Unexpected sign-in | Ask IT to review and suspend the affected session |
| Lost managed device | Confirm the asset record and check the last device report |
| Unplanned server change | Pause related maintenance and notify the system owner |

1. Assign one person to coordinate the response and one to keep the timeline.
2. Record when each action was taken and whom it affected. Use UTC for the incident timeline.
3. Preserve relevant records in the restricted ticket workspace. Share the ticket reference with responders who already have access.
4. Confirm containment with the relevant system owner before moving to recovery.

On a Windows workstation, use this command to record the current UTC time.

```powershell
[DateTime]::UtcNow.ToString('o')
```

## Restore and review

Ask the system owner to verify normal operation after recovery. The incident owner records which services came back, who checked them, and any follow-up work. If the incident interrupted field dispatch, send the status and expected restart time to the Operations duty lead.

Schedule the review within five working days. Pick a named owner and due date for every corrective action. Keep customer communications and personnel details in their approved channels.
